//! Requests to Microsoft Graph for one account.
//!
//! OneDrive slows down who asks too much, and connections break. So a request
//! that got no proper answer is repeated for a while before it fails, and all
//! requests of the account wait when OneDrive asks one of them to.

use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use reqwest::header::RETRY_AFTER;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use tokio::sync::{Mutex, OwnedMutexGuard, watch};
use tokio::time::Instant;
use url::Url;

use super::App;
use crate::http::Uploader;
use crate::place::AccountId;
use crate::secrets::SecretStore;
use crate::{Error, Result, http};

/// How long requests are repeated.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    /// The pause after the first failure. It doubles every time.
    pub first: Duration,
    /// The longest pause Unikat takes by itself.
    pub longest: Duration,
    /// The longest pause OneDrive can ask for.
    pub longest_asked: Duration,
    /// How often a request is sent at most.
    pub attempts: u32,
}

impl Default for Patience {
    /// Two minutes without a connection, more if OneDrive asks for it.
    fn default() -> Self {
        Self {
            first: Duration::from_secs(1),
            longest: Duration::from_secs(60),
            longest_asked: Duration::from_secs(600),
            attempts: 8,
        }
    }
}

/// Counts the attempts of one request.
pub(super) struct Attempts {
    patience: Patience,
    failed: u32,
}

/// Why a request has to be repeated.
#[derive(Debug)]
pub(super) struct Later {
    pub error: Error,
    /// The pause OneDrive asked for.
    pub wait: Option<Duration>,
    /// Whether OneDrive may have done what it was asked for all the same.
    pub maybe_done: bool,
}

impl Attempts {
    /// Waits before the next attempt, or fails if there were enough.
    pub async fn next(&mut self, later: Later) -> Result<()> {
        self.failed += 1;
        let own = self.patience.first.saturating_mul(1 << (self.failed - 1).min(16)).min(self.patience.longest);
        let wait = later.wait.unwrap_or(own);
        if self.failed >= self.patience.attempts || wait > self.patience.longest_asked {
            return Err(later.error);
        }
        tracing::info!(error = %later.error, ?wait, "OneDrive did not answer properly, trying again");
        tokio::time::sleep(wait).await;
        Ok(())
    }
}

/// What the token endpoint returns. Never printed.
#[derive(Deserialize)]
pub(super) struct TokenAnswer {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
    pub scope: Option<String>,
}

#[derive(Default)]
struct Tokens {
    access: Option<AccessToken>,
    /// Read from the keychain when it is first needed.
    refresh: Option<String>,
}

struct AccessToken {
    token: String,
    renew_at: Instant,
}

pub(super) struct Session {
    app: Arc<App>,
    http: Client,
    uploads: Uploader,
    secrets: Arc<dyn SecretStore>,
    patience: Patience,
    account: AccountId,
    tokens: Arc<Mutex<Tokens>>,
    /// Whether the user signs out or has done so. Nothing is written to the
    /// keychain then, and a renewal that is under way ends.
    closed: watch::Sender<bool>,
    /// OneDrive asked for a break until then.
    paused_until: StdMutex<Option<Instant>>,
}

/// An answer that was read to its end.
pub(super) struct Answer {
    pub status: StatusCode,
    pub body: Vec<u8>,
}

impl Answer {
    /// The content of a good answer.
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        if !self.status.is_success() {
            return Err(Error::Refused(self.refusal()));
        }
        // The error text of the parser can quote names of files.
        serde_json::from_slice(&self.body)
            .map_err(|error| Error::Refused(format!("unexpected answer ({:?})", error.classify())))
    }

    /// Why OneDrive refused, for people.
    pub fn refusal(&self) -> String {
        #[derive(Deserialize)]
        struct Body {
            error: Details,
        }
        #[derive(Deserialize)]
        struct Details {
            #[serde(default)]
            code: String,
            #[serde(default)]
            message: String,
        }
        let status = self.status.as_u16();
        match serde_json::from_slice::<Body>(&self.body) {
            Ok(Body { error }) => format!("{} ({}, HTTP {status})", shorten(&error.message), shorten(&error.code)),
            Err(_) => format!("HTTP {status}"),
        }
    }
}

/// The first line of a text from a server, not too long.
pub(super) fn shorten(text: &str) -> String {
    text.lines().next().unwrap_or_default().chars().filter(|c| !c.is_control()).take(300).collect()
}

impl Session {
    pub fn new(
        app: Arc<App>,
        http: Client,
        uploads: Uploader,
        secrets: Arc<dyn SecretStore>,
        patience: Patience,
        account: AccountId,
    ) -> Self {
        Self {
            app,
            http,
            uploads,
            secrets,
            patience,
            account,
            tokens: Arc::default(),
            closed: watch::Sender::new(false),
            paused_until: StdMutex::default(),
        }
    }

    pub fn account(&self) -> &AccountId {
        &self.account
    }

    /// The address of something in Graph.
    pub fn url(&self, path: &[&str], query: &str) -> Url {
        let mut url = self.app.graph.clone();
        url.path_segments_mut().expect("an address with a path").pop_if_empty().extend(path);
        url.set_query((!query.is_empty()).then_some(query));
        url
    }

    /// Whether an address that came from a server may get the token.
    pub fn is_graph(&self, url: &Url) -> bool {
        url.origin() == self.app.graph.origin()
    }

    /// Uses these tokens from now on, and keeps them if `keep` is set.
    pub async fn adopt(&self, answer: &TokenAnswer, keep: bool) -> Result<()> {
        let mut tokens = self.tokens.clone().lock_owned().await;
        if keep {
            let refresh = answer
                .refresh_token
                .clone()
                .ok_or_else(|| Error::Refused("Microsoft gave no permission to stay signed in".into()))?;
            save(self.secrets.clone(), self.account.clone(), refresh.clone()).await?;
            tokens.refresh = Some(refresh);
            self.closed.send_replace(false);
        }
        tokens.access = Some(AccessToken::new(answer));
        Ok(())
    }

    /// Signs out.
    pub async fn close(&self) -> Result<()> {
        self.closed.send_replace(true);
        // A renewal that is under way holds this until it has ended, so it
        // cannot write its token to the keychain afterwards.
        let mut tokens = self.tokens.clone().lock_owned().await;
        let (secrets, name) = (self.secrets.clone(), entry(&self.account));
        let deleted = blocking(move || secrets.delete(&name)).await;
        match &deleted {
            Ok(()) => *tokens = Tokens::default(),
            Err(_) => drop(self.closed.send_replace(false)),
        }
        deleted
    }

    /// Makes sure that the account is signed in, by getting a new token.
    pub async fn check(&self) -> Result<()> {
        self.tokens.lock().await.access = None;
        self.access_token(None).await.map(drop)
    }

    /// A token for the next request. `refused` is one that did not work.
    async fn access_token(&self, refused: Option<&str>) -> Result<String> {
        let tokens = self.tokens.clone().lock_owned().await;
        if *self.closed.borrow() {
            return Err(Error::SignedOut);
        }
        if let Some(access) = &tokens.access
            && Instant::now() < access.renew_at
            && refused != Some(access.token.as_str())
        {
            return Ok(access.token.clone());
        }
        // Finishes also if nobody waits for it any more: Microsoft may give a
        // new refresh token, and that must not get lost.
        let renewal = Renewal {
            app: self.app.clone(),
            http: self.http.clone(),
            secrets: self.secrets.clone(),
            account: self.account.clone(),
            patience: self.patience,
            closed: self.closed.subscribe(),
        };
        tokio::spawn(renewal.run(tokens)).await.map_err(|error| Error::Internal(error.to_string()))?
    }

    pub fn attempts(&self) -> Attempts {
        Attempts { patience: self.patience, failed: 0 }
    }

    /// Sends a request once. The outer error is final.
    pub async fn send(&self, request: RequestBuilder) -> Result<Result<Response, Later>> {
        self.pause_is_over().await;
        let mut refused: Option<String> = None;
        loop {
            let token = self.access_token(refused.as_deref()).await?;
            let request = request.try_clone().expect("the request has no stream");
            let response = match request.bearer_auth(&token).send().await {
                Ok(response) => response,
                Err(error) if error.is_builder() || error.is_redirect() => return Err(http::offline(error)),
                Err(error) => {
                    let maybe_done = !error.is_connect();
                    return Ok(Err(Later { error: http::offline(error), wait: None, maybe_done }));
                }
            };
            match response.status() {
                StatusCode::UNAUTHORIZED if refused.is_none() => refused = Some(token),
                StatusCode::UNAUTHORIZED => return Err(Error::SignedOut),
                _ => return Ok(self.unless_busy(response)),
            }
        }
    }

    /// Whether OneDrive has done what it was asked for, or wants to be asked
    /// again later.
    fn unless_busy(&self, response: Response) -> Result<Response, Later> {
        let status = response.status();
        if !matches!(status.as_u16(), 408 | 429 | 500 | 502 | 503 | 504 | 509) {
            return Ok(response);
        }
        let wait = retry_after(&response);
        if let Some(wait) = wait {
            self.pause(wait);
        }
        let error = Error::Offline(format!("OneDrive is busy (HTTP {})", status.as_u16()));
        Err(Later { error, wait, maybe_done: status != StatusCode::TOO_MANY_REQUESTS })
    }

    /// Sends something once to an address that is a key by itself and must not
    /// get the token, and reads the answer.
    pub async fn send_open(&self, request: RequestBuilder, body: Arc<Vec<u8>>) -> Result<Answer, Later> {
        self.pause_is_over().await;
        let later = |error| Later { error, wait: None, maybe_done: true };
        let response = self.unless_busy(self.uploads.send(request, body).await.map_err(later)?)?;
        let status = response.status();
        Ok(Answer { status, body: self.uploads.read(response).await.map_err(later)? })
    }

    pub fn uploads(&self) -> &Client {
        self.uploads.http()
    }

    pub fn http(&self) -> &Client {
        &self.http
    }

    /// Reads something, however often it takes.
    pub async fn get(&self, url: Url) -> Result<Answer> {
        let mut attempts = self.attempts();
        loop {
            match self.answer(self.http.get(url.clone())).await? {
                Ok(answer) => return Ok(answer),
                Err(later) => attempts.next(later).await?,
            }
        }
    }

    /// Sends a request once and reads the answer. The outer error is final.
    pub async fn answer(&self, request: RequestBuilder) -> Result<Result<Answer, Later>> {
        let response = match self.send(request).await? {
            Ok(response) => response,
            Err(later) => return Ok(Err(later)),
        };
        let status = response.status();
        match http::read(response).await {
            Ok(body) => Ok(Ok(Answer { status, body })),
            Err(error @ Error::Offline(_)) => Ok(Err(Later { error, wait: None, maybe_done: true })),
            Err(error) => Err(error),
        }
    }

    fn pause(&self, wait: Duration) {
        let until = Instant::now() + wait.min(self.patience.longest_asked);
        let mut paused = self.paused_until.lock().unwrap_or_else(PoisonError::into_inner);
        *paused = Some(paused.map_or(until, |before| before.max(until)));
    }

    async fn pause_is_over(&self) {
        loop {
            let until = *self.paused_until.lock().unwrap_or_else(PoisonError::into_inner);
            match until {
                Some(until) if until > Instant::now() => tokio::time::sleep_until(until).await,
                _ => return,
            }
        }
    }
}

impl AccessToken {
    fn new(answer: &TokenAnswer) -> Self {
        // Without a time it is used until it is refused.
        let lifetime = Duration::from_secs(answer.expires_in.unwrap_or(3600).min(86_400));
        let renew_at = Instant::now() + lifetime.saturating_sub(Duration::from_secs(120));
        Self { token: answer.access_token.clone(), renew_at }
    }
}

/// How long OneDrive wants to be left alone.
fn retry_after(response: &Response) -> Option<Duration> {
    let seconds = response.headers().get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()?;
    Some(Duration::from_secs(seconds))
}

/// Gets a new access token with the refresh token.
struct Renewal {
    app: Arc<App>,
    http: Client,
    secrets: Arc<dyn SecretStore>,
    account: AccountId,
    patience: Patience,
    closed: watch::Receiver<bool>,
}

impl Renewal {
    async fn run(mut self, mut tokens: OwnedMutexGuard<Tokens>) -> Result<String> {
        let refresh = match &tokens.refresh {
            Some(refresh) => refresh.clone(),
            None => {
                let (secrets, name) = (self.secrets.clone(), entry(&self.account));
                blocking(move || secrets.get(&name)).await?.ok_or(Error::SignedOut)?
            }
        };
        let form =
            [("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", self.app.client_id.as_str())];
        let mut attempts = Attempts { patience: self.patience, failed: 0 };
        let asking = async {
            loop {
                match request_token(&self.app, &self.http, &form).await? {
                    Ok(answer) => return Ok::<_, Error>(answer),
                    Err(later) => attempts.next(later).await?,
                }
            }
        };
        let answer = tokio::select! {
            answer = asking => answer?,
            // Without a connection, asking can take minutes.
            Ok(_) = self.closed.wait_for(|closed| *closed) => return Err(Error::SignedOut),
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(refusal) => {
                tracing::warn!(error = %refusal.error, "Microsoft gives no new token");
                tokens.refresh = None;
                return Err(refusal.when_renewing());
            }
        };
        if let Some(new) = answer.refresh_token.clone().filter(|new| *new != refresh)
            && let Err(error) = save(self.secrets.clone(), self.account.clone(), new).await
        {
            // The old one stays valid, and the next renewal tries again.
            tracing::warn!(%error, "could not keep the new token");
        }
        tokens.refresh = Some(answer.refresh_token.clone().unwrap_or(refresh));
        let access = AccessToken::new(&answer);
        let token = access.token.clone();
        tokens.access = Some(access);
        Ok(token)
    }
}

/// An error in the words of OAuth.
#[derive(Debug, Deserialize)]
pub(super) struct Refusal {
    pub error: String,
    #[serde(default)]
    pub error_description: String,
}

impl Refusal {
    /// The user has to act in the browser again, unless the request itself
    /// was wrong.
    fn when_renewing(&self) -> Error {
        match self.error.as_str() {
            "invalid_grant" | "interaction_required" | "consent_required" | "login_required" => Error::SignedOut,
            _ => Error::Refused(self.text()),
        }
    }

    pub fn text(&self) -> String {
        format!("{} ({})", shorten(&self.error_description), shorten(&self.error))
    }
}

/// Asks once for tokens. The outer error is final, the next one means that
/// the request can be repeated, and the inner one is Microsoft's refusal.
pub(super) async fn request_token(
    app: &App,
    http: &Client,
    form: &[(&str, &str)],
) -> Result<Result<Result<TokenAnswer, Refusal>, Later>> {
    let url = app.login.join("common/oauth2/v2.0/token").expect("a valid address");
    let later = |error, wait| Ok(Err(Later { error, wait, maybe_done: true }));
    let response = match http.post(url).form(form).send().await {
        Ok(response) => response,
        Err(error) => return later(http::offline(error), None),
    };
    let status = response.status();
    if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
        let wait = retry_after(&response);
        return later(Error::Offline(format!("Microsoft is busy (HTTP {})", status.as_u16())), wait);
    }
    let body = match http::read(response).await {
        Ok(body) => body,
        Err(error @ Error::Offline(_)) => return later(error, None),
        Err(error) => return Err(error),
    };
    let unexpected = |_| Error::Refused(format!("unexpected answer to the sign-in (HTTP {})", status.as_u16()));
    Ok(Ok(if status.is_success() {
        Ok(serde_json::from_slice(&body).map_err(unexpected)?)
    } else {
        Err(serde_json::from_slice(&body).map_err(unexpected)?)
    }))
}

/// The name of an account's entry in the keychain.
fn entry(account: &AccountId) -> String {
    format!("onedrive/{}", account.0)
}

async fn save(secrets: Arc<dyn SecretStore>, account: AccountId, refresh: String) -> Result<()> {
    blocking(move || secrets.set(&entry(&account), &refresh)).await
}

/// The keychain can wait for the user, and on Linux it cannot be used from
/// the threads of the runtime.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|error| Error::Internal(error.to_string()))?
}

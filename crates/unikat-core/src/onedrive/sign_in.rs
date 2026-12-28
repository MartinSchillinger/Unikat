//! Signing in to an account in the browser.
//!
//! OAuth 2.0 for native apps: the authorization code flow with PKCE
//! (RFC 7636), and a redirect to a port on this computer (RFC 8252).

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::select_all;
use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use url::Url;

use super::session::{Refusal, Session, request_token};
use super::{Access, Account, AccountKind, OneDrive, drive_key};
use crate::place::AccountId;
use crate::{Error, Result};

/// How long the user has for signing in.
const FOR_THE_USER: Duration = Duration::from_secs(15 * 60);

/// How long the browser has for sending its request once it is connected.
const FOR_THE_BROWSER: Duration = Duration::from_secs(10);

/// The longest request that is read. Codes from Microsoft have a few
/// kilobytes.
const LONGEST_REQUEST: usize = 64 * 1024;

/// A sign-in that waits for the user. Dropping it calls it off.
pub struct SignIn {
    onedrive: Arc<OneDrive>,
    access: Access,
    url: Url,
    listeners: Vec<TcpListener>,
    redirect_uri: String,
    state: String,
    verifier: String,
}

/// 32 random bytes as text.
fn random_token() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

impl SignIn {
    pub(super) async fn start(onedrive: Arc<OneDrive>, access: Access, email: Option<&str>) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let mut listeners = vec![listener];
        // Browsers may try IPv6 first. Without it they go on to IPv4.
        if let Ok(listener) = TcpListener::bind(("::1", port)).await {
            listeners.push(listener);
        }
        // Microsoft wants the address as it is registered, without a path.
        let redirect_uri = format!("http://localhost:{port}");
        let (state, verifier) = (random_token(), random_token());
        let mut url = onedrive.app.login.join("common/oauth2/v2.0/authorize").expect("a valid address");
        url.query_pairs_mut()
            .append_pair("client_id", &onedrive.app.client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("scope", access.scopes())
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge(&verifier))
            .append_pair("code_challenge_method", "S256");
        match email {
            Some(email) => url.query_pairs_mut().append_pair("login_hint", email),
            // Or the browser takes the account it knows without asking, and
            // there is no way to add a second one.
            None => url.query_pairs_mut().append_pair("prompt", "select_account"),
        };
        Ok(Self { onedrive, access, url, listeners, redirect_uri, state, verifier })
    }

    /// The page to open in the browser.
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// Waits until the user has signed in, and keeps the token in the
    /// keychain.
    pub async fn finish(self) -> Result<Account> {
        let code = timeout(FOR_THE_USER, self.code())
            .await
            .map_err(|_| Error::Offline("nobody signed in in the browser".into()))??;
        let app = &self.onedrive.app;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &self.redirect_uri),
            ("client_id", &app.client_id),
            ("code_verifier", &self.verifier),
        ];
        // A code works once, so this is not repeated.
        let tokens = request_token(app, &self.onedrive.http, &form)
            .await?
            .map_err(|later| later.error)?
            .map_err(|refusal| self.refused(refusal))?;
        let shared_access = tokens.scope.as_deref().unwrap_or_default().to_ascii_lowercase().contains("readwrite.all");

        // Only the account itself knows which one it is.
        let unknown = Session::new(
            app.clone(),
            self.onedrive.http.clone(),
            self.onedrive.uploads.clone(),
            self.onedrive.secrets.clone(),
            self.onedrive.patience,
            AccountId(String::new()),
        );
        unknown.adopt(&tokens, false).await?;
        let account = Account { shared_access, ..describe(&unknown).await? };
        self.onedrive.session(&account.id).adopt(&tokens, true).await?;
        Ok(account)
    }

    /// Waits for the browser to come back with a code.
    async fn code(&self) -> Result<String> {
        // Browsers also open connections without using them. One of those
        // must not keep the others waiting.
        let mut open = FuturesUnordered::new();
        loop {
            let accept = select_all(self.listeners.iter().map(|listener| Box::pin(listener.accept())));
            tokio::select! {
                (accepted, ..) = accept => open.push(self.answer(accepted?.0)),
                Some(result) = open.next() => if let Some(result) = result {
                    return result;
                },
            }
        }
    }

    /// Answers one request. Anything but the end of this sign-in is `None`:
    /// every program on this computer and every web page can send requests to
    /// the port, and none of them may end the sign-in.
    async fn answer(&self, mut stream: TcpStream) -> Option<Result<String>> {
        let request = timeout(FOR_THE_BROWSER, read_request(&mut stream)).await.ok()??;
        let result = self.parse(&request);
        let (status, page) = match &result {
            Some(Ok(_)) => ("200 OK", SUCCESS),
            Some(Err(_)) => ("200 OK", FAILURE),
            None => ("404 Not Found", ""),
        };
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        // The code is what matters, not whether the page is shown.
        let _ = timeout(FOR_THE_BROWSER, async {
            stream.write_all(answer.as_bytes()).await?;
            stream.shutdown().await
        })
        .await;
        result
    }

    fn parse(&self, request: &str) -> Option<Result<String>> {
        let target = request.strip_prefix("GET ")?.split_whitespace().next()?;
        let url = Url::parse(&self.redirect_uri).ok()?.join(target).ok()?;
        let value = |name| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        if url.path() != "/" || value("state")? != self.state {
            return None;
        }
        if let Some(error) = value("error") {
            let error_description = value("error_description").unwrap_or_default();
            return Some(Err(self.refused(Refusal { error, error_description })));
        }
        value("code").map(Ok)
    }

    fn refused(&self, refusal: Refusal) -> Error {
        // Nobody consented yet and the user may not, an administrator has to
        // consent, or can be asked to.
        const ADMIN: [&str; 3] = ["AADSTS65001", "AADSTS90094", "AADSTS90095"];
        if ADMIN.iter().any(|code| refusal.error_description.contains(code)) {
            let app = &self.onedrive.app;
            let mut url = app.login.join("organizations/v2.0/adminconsent").expect("a valid address");
            url.query_pairs_mut()
                .append_pair("client_id", &app.client_id)
                .append_pair("scope", self.access.scopes())
                .append_pair("redirect_uri", "http://localhost");
            return Error::AdminConsent(url);
        }
        if refusal.error == "access_denied" { Error::Declined } else { Error::Refused(refusal.text()) }
    }
}

/// The head of a request, if it ends.
async fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut request = Vec::new();
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        // A connection that breaks here was none that mattered: the browser
        // shows an error, and the user can try again.
        if request.len() > LONGEST_REQUEST || stream.read_buf(&mut request).await.ok()? == 0 {
            return None;
        }
    }
    String::from_utf8(request).ok()
}

/// Asks an account who it is.
async fn describe(session: &Session) -> Result<Account> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Drive {
        id: String,
        drive_type: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct User {
        mail: Option<String>,
        user_principal_name: Option<String>,
    }
    let drive: Drive = session.get(session.url(&["me", "drive"], "$select=id,driveType")).await?.json()?;
    let user: User = session.get(session.url(&["me"], "$select=mail,userPrincipalName")).await?.json()?;
    let kind = if drive.drive_type == "personal" { AccountKind::Personal } else { AccountKind::Business };
    let email = user.mail.filter(|mail| !mail.is_empty()).or(user.user_principal_name).unwrap_or_default();
    Ok(Account { id: AccountId(drive_key(&drive.id)), kind, email, shared_access: false })
}

const SUCCESS: &str = "<!doctype html><meta charset=utf-8><title>Unikat</title>\
<body style=\"font-family:system-ui;text-align:center;margin-top:20vh\"><h1>Unikat</h1>\
<p lang=de>Du bist angemeldet und kannst dieses Fenster schließen.</p>\
<p lang=en>You are signed in and can close this window.</p>";

const FAILURE: &str = "<!doctype html><meta charset=utf-8><title>Unikat</title>\
<body style=\"font-family:system-ui;text-align:center;margin-top:20vh\"><h1>Unikat</h1>\
<p lang=de>Die Anmeldung hat nicht geklappt. In Unikat steht, warum.</p>\
<p lang=en>Signing in did not work. Unikat says why.</p>";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_matches_the_example_of_rfc_7636() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_ne!(random_token(), random_token());
        assert!(random_token().len() >= 43, "RFC 7636 asks for 43 characters");
    }
}

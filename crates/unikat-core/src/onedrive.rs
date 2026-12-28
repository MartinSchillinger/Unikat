//! OneDrive accounts, read and changed online over Microsoft Graph.
//!
//! Unikat is a public client of an app registration in Microsoft Entra ("any
//! organization and personal Microsoft accounts", platform "mobile and
//! desktop", redirect `http://localhost`): no client secret, PKCE, and the
//! `common` authority, so that private and business accounts both work.
//!
//! The settings know the [`Account`]s, the keychain has one refresh token for
//! each. Everything else is asked from Microsoft when it is needed.

mod files;
mod session;
mod sign_in;
mod synced;
#[cfg(test)]
mod tests;
mod upload;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use url::Url;

pub use files::OneDriveStorage;
pub use sign_in::SignIn;
pub use synced::synced_folders;

use crate::http::Uploader;
use crate::place::AccountId;
use crate::secrets::SecretStore;
use crate::{Result, http};
use session::{Patience, Session};

/// The application id of Unikat's registration at Microsoft. It is no
/// secret: every sign-in shows it. Empty as long as there is no registration.
const CLIENT_ID: &str = "";

/// Overrides [`CLIENT_ID`], for trying another registration.
pub const CLIENT_ID_ENV: &str = "UNIKAT_MICROSOFT_CLIENT_ID";

/// Who Unikat is to Microsoft, and where it talks to it.
#[derive(Debug, Clone)]
pub struct App {
    client_id: String,
    /// Where users sign in.
    login: Url,
    /// Where the files are.
    graph: Url,
}

impl App {
    /// The registration this Unikat uses, if it has one.
    pub fn configured() -> Option<Self> {
        let id = std::env::var(CLIENT_ID_ENV).unwrap_or_else(|_| CLIENT_ID.to_owned());
        let id = id.trim();
        let url = |url| Url::parse(url).expect("a valid address");
        (!id.is_empty())
            .then(|| Self::at(id, url("https://login.microsoftonline.com/"), url("https://graph.microsoft.com/v1.0/")))
    }

    /// The same with other servers, for tests. Both addresses end with `/`.
    pub fn at(client_id: &str, login: Url, graph: Url) -> Self {
        Self { client_id: client_id.to_owned(), login, graph }
    }
}

/// What an account may be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The files in the account's own OneDrive.
    Own,
    /// Also folders others have shared. Microsoft has no smaller right for
    /// that than one to all files the account can reach, so it is only asked
    /// for when the user wants to search those folders.
    Shared,
}

impl Access {
    fn scopes(self) -> &'static str {
        match self {
            Access::Own => "offline_access User.Read Files.ReadWrite",
            Access::Shared => "offline_access User.Read Files.ReadWrite Files.ReadWrite.All",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Personal,
    Business,
}

/// An account that was signed in to. Holds nothing secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The id of its OneDrive, so it stays the same with every sign-in.
    pub id: AccountId,
    pub kind: AccountKind,
    /// The address the user signs in with.
    pub email: String,
    /// Whether the user allowed [`Access::Shared`].
    #[serde(default)]
    pub shared_access: bool,
}

/// The way to all OneDrive accounts. Its futures need a Tokio runtime.
pub struct OneDrive {
    app: Arc<App>,
    http: reqwest::Client,
    uploads: Uploader,
    secrets: Arc<dyn SecretStore>,
    patience: Patience,
    /// One session for each account, so that everything that uses the account
    /// shares its token and waits together when OneDrive wants a break.
    sessions: Mutex<HashMap<AccountId, Arc<Session>>>,
}

impl OneDrive {
    pub fn new(app: App, secrets: Arc<dyn SecretStore>) -> Result<Self> {
        Ok(Self {
            app: Arc::new(app),
            http: http::client()?,
            uploads: Uploader::new()?,
            secrets,
            patience: Patience::default(),
            sessions: Mutex::default(),
        })
    }

    fn session(&self, account: &AccountId) -> Arc<Session> {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        sessions
            .entry(account.clone())
            .or_insert_with(|| {
                let (app, http, secrets) = (self.app.clone(), self.http.clone(), self.secrets.clone());
                Arc::new(Session::new(app, http, self.uploads.clone(), secrets, self.patience, account.clone()))
            })
            .clone()
    }

    /// Starts signing in to an account. Without `email`, the user picks the
    /// account in the browser, also if one is signed in there already.
    pub async fn sign_in(self: &Arc<Self>, access: Access, email: Option<&str>) -> Result<SignIn> {
        SignIn::start(self.clone(), access, email).await
    }

    /// Asks Microsoft whether the account is still signed in. Fails with
    /// [`Error::SignedOut`](crate::Error::SignedOut) if not.
    pub async fn check(&self, account: &AccountId) -> Result<()> {
        self.session(account).check().await
    }

    /// Forgets the token of an account, in the keychain too. Searches that
    /// still use the account end with an error.
    pub async fn sign_out(&self, account: &AccountId) -> Result<()> {
        self.session(account).close().await
    }

    /// The files of a folder, see [`Place::OneDrive`](crate::place::Place).
    /// Folders in `excluded` are left out like in
    /// [`RuleSet::excluded`](crate::rules::RuleSet::excluded), and those that
    /// others have shared unless `shared` is set.
    pub fn storage(&self, account: &AccountId, folder: &str, excluded: &[String], shared: bool) -> OneDriveStorage {
        OneDriveStorage::new(self.session(account), folder, excluded, shared)
    }

    /// The names of the folders in a folder of the account's own OneDrive,
    /// for choosing one.
    pub async fn folders(&self, account: &AccountId, folder: &str) -> Result<Vec<String>> {
        files::folders(&self.session(account), folder).await
    }

    /// Whether a path in the account's own OneDrive is a folder that can be
    /// searched, and not a file or a shortcut to what somebody else has
    /// shared. [`Error::Gone`] if there is nothing. The top is empty.
    pub async fn is_folder(&self, account: &AccountId, path: &str) -> Result<bool> {
        files::is_folder(&self.session(account), path).await
    }
}

/// One form for the id of a drive. Those of private accounts are hexadecimal
/// numbers that Microsoft writes in upper or lower case, and sometimes
/// without the zeros in front.
fn drive_key(id: &str) -> String {
    if id.len() <= 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        format!("{:0>16}", id.to_ascii_lowercase())
    } else {
        id.to_owned()
    }
}

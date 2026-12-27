//! The OneDrive accounts the user signed in to.
//!
//! Which ones there are is saved with the settings. Whether they are still
//! signed in, only Microsoft knows: Unikat asks at the start. Views read both
//! from here, and `cx.observe_global::<Accounts>` tells about every change.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, Global, SharedString, Task};
use serde_json::Value;
use unikat_core::onedrive::{Access, Account, AccountKind, OneDrive};
use unikat_core::place::AccountId;
use unikat_core::secrets::Keychain;
use unikat_core::{Error, Result, onedrive};
use url::Url;

use crate::i18n::{t, t_args};
use crate::settings_file::{self, Section, Setting};
use crate::{background, toast};

/// The accounts as they are saved.
#[derive(Debug, Clone, Default)]
pub struct AccountSettings {
    accounts: Vec<Account>,
    /// Entries this version cannot read. They stay in the file.
    unknown: Vec<Value>,
}

impl Global for AccountSettings {}

impl Setting for AccountSettings {
    const SECTION: &'static str = "onedrive";

    fn read(section: &Section) -> Self {
        let mut settings = Self::default();
        let saved = match section.get::<Vec<Value>>("accounts") {
            None => return settings,
            Some(Ok(saved)) => saved,
            Some(Err(_)) => section.get::<Value>("accounts").and_then(|value| value.ok()).into_iter().collect(),
        };
        for value in saved {
            match serde_json::from_value(value.clone()) {
                Ok(account) => settings.accounts.push(account),
                Err(error) => {
                    tracing::warn!(kind = ?error.classify(), "cannot read a saved account");
                    settings.unknown.push(value);
                }
            }
        }
        settings
    }

    fn write(&self, section: &mut Section) {
        let accounts = self.accounts.iter().map(|account| serde_json::to_value(account).expect("an account is JSON"));
        section.set("accounts", accounts.chain(self.unknown.iter().cloned()).collect::<Vec<_>>());
    }
}

/// Whether an account can be used now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    /// Nobody asked yet, or the answer is not there yet.
    #[default]
    Unknown,
    SignedIn,
    /// The user has to sign in again.
    SignedOut,
    /// Microsoft or the keychain cannot be asked, for this reason.
    Unreachable(SharedString),
}

/// A sign-in that waits for the user.
struct Waiting {
    /// The page in the browser, once there is one.
    url: Option<Url>,
    /// Dropping it calls the sign-in off.
    _task: Task<()>,
}

#[derive(Default)]
pub struct Accounts {
    /// `None` if this Unikat is not registered at Microsoft.
    onedrive: Option<Arc<OneDrive>>,
    status: HashMap<AccountId, Status>,
    sign_in: Option<Waiting>,
    /// Where an administrator can allow Unikat, after a sign-in failed for
    /// want of that.
    admin_consent: Option<Url>,
}

impl Global for Accounts {}

/// Gets the accounts ready. Asks nobody yet, see [`check`].
pub fn init(settings: AccountSettings, cx: &mut App) {
    cx.set_global(settings);
    let onedrive = onedrive::App::configured().and_then(|app| {
        OneDrive::new(app, Arc::new(Keychain))
            .inspect_err(|error| tracing::error!(%error, "OneDrive cannot be used"))
            .ok() // the settings then say that OneDrive cannot be used
    });
    cx.set_global(Accounts { onedrive: onedrive.map(Arc::new), ..Accounts::default() });
}

/// Uses another way to OneDrive, for tests.
pub fn connect(onedrive: Arc<OneDrive>, cx: &mut App) {
    cx.global_mut::<Accounts>().onedrive = Some(onedrive);
}

/// The way to the files of the accounts, unless this Unikat is not
/// registered at Microsoft.
pub fn onedrive(cx: &App) -> Option<Arc<OneDrive>> {
    cx.global::<Accounts>().onedrive.clone()
}

/// The accounts, in the order they were added.
pub fn list(cx: &App) -> Vec<Account> {
    settings_file::get::<AccountSettings>(cx).accounts
}

/// How many saved accounts this version cannot read.
pub fn unknown(cx: &App) -> usize {
    settings_file::get::<AccountSettings>(cx).unknown.len()
}

pub fn status(account: &AccountId, cx: &App) -> Status {
    cx.global::<Accounts>().status.get(account).cloned().unwrap_or_default()
}

/// What an account is called: "OneDrive privat". The address tells two of
/// the same kind apart.
pub fn name(account: &Account, cx: &App) -> SharedString {
    t(
        cx,
        match account.kind {
            AccountKind::Personal => "account-personal",
            AccountKind::Business => "account-business",
        },
    )
}

/// Whether a sign-in waits for the user.
pub fn is_signing_in(cx: &App) -> bool {
    cx.global::<Accounts>().sign_in.is_some()
}

/// The page where the user signs in, while Unikat waits for that.
pub fn sign_in_url(cx: &App) -> Option<Url> {
    cx.global::<Accounts>().sign_in.as_ref()?.url.clone()
}

/// Where an administrator can allow Unikat, if the last sign-in needs that.
pub fn admin_consent(cx: &App) -> Option<Url> {
    cx.global::<Accounts>().admin_consent.clone()
}

/// Asks Microsoft for every account whether it is still signed in.
pub fn check(cx: &mut App) {
    for account in list(cx) {
        check_one(account.id, cx);
    }
}

/// Asks Microsoft whether this account is still signed in.
pub fn check_one(id: AccountId, cx: &mut App) {
    let Some(onedrive) = onedrive(cx) else { return };
    cx.global_mut::<Accounts>().status.remove(&id);
    let account = id.clone();
    let checked = background::run(async move { onedrive.check(&account).await });
    cx.spawn(async move |cx| {
        let result = checked.await;
        cx.update(|cx| {
            let status = match result {
                Ok(()) => Status::SignedIn,
                Err(Error::SignedOut) => Status::SignedOut,
                Err(error) => {
                    // The account says so in the sidebar and the settings.
                    tracing::warn!(%error, "could not check an account");
                    Status::Unreachable(describe(&error, cx))
                }
            };
            // A sign-in or sign-out that happened meanwhile knows better.
            if list(cx).iter().any(|account| account.id == id) {
                cx.global_mut::<Accounts>().status.entry(id).or_insert(status);
            }
        });
    })
    .detach();
}

/// Opens the browser for signing in to an account: to a known one, or to one
/// the user picks there. One sign-in runs at a time.
pub fn sign_in(access: Access, known: Option<Account>, cx: &mut App) {
    let Some(onedrive) = onedrive(cx) else { return };
    let task = cx.spawn(async move |cx| {
        let result = async {
            let started = background::run(async move {
                onedrive.sign_in(access, known.map(|account| account.email).as_deref()).await
            });
            let started = started.await?;
            cx.update(|cx| {
                cx.open_url(started.url().as_str());
                if let Some(waiting) = &mut cx.global_mut::<Accounts>().sign_in {
                    waiting.url = Some(started.url().clone());
                }
            });
            background::run(started.finish()).await
        }
        .await;
        cx.update(|cx| signed_in(result, cx));
    });
    let accounts = cx.global_mut::<Accounts>();
    accounts.admin_consent = None;
    accounts.sign_in = Some(Waiting { url: None, _task: task });
}

/// Stops waiting for the user. Nothing was changed yet.
pub fn cancel_sign_in(cx: &mut App) {
    cx.global_mut::<Accounts>().sign_in = None;
}

fn signed_in(result: Result<Account>, cx: &mut App) {
    match result {
        Ok(account) => {
            let id = account.id.clone();
            settings_file::update::<AccountSettings>(cx, |settings| {
                match settings.accounts.iter_mut().find(|known| known.id == account.id) {
                    Some(known) => *known = account,
                    None => settings.accounts.push(account),
                }
            });
            cx.global_mut::<Accounts>().status.insert(id, Status::SignedIn);
        }
        Err(Error::AdminConsent(url)) => cx.global_mut::<Accounts>().admin_consent = Some(url),
        Err(error) => toast::error(t_args(cx, "account-sign-in-failed", &[("details", &describe(&error, cx))]), cx),
    }
    cx.global_mut::<Accounts>().sign_in = None;
}

/// Signs out of an account and removes it from Unikat. Its files stay as
/// they are.
pub fn sign_out(id: AccountId, cx: &mut App) {
    let Some(onedrive) = onedrive(cx) else { return };
    let account = id.clone();
    let signed_out = background::run(async move { onedrive.sign_out(&account).await });
    cx.spawn(async move |cx| {
        let result = signed_out.await;
        cx.update(|cx| match result {
            Ok(()) => {
                settings_file::update::<AccountSettings>(cx, |settings| settings.accounts.retain(|a| a.id != id));
                cx.global_mut::<Accounts>().status.remove(&id);
            }
            Err(error) => {
                let details = describe(&error, cx);
                toast::error(t_args(cx, "account-sign-out-failed", &[("details", &details)]), cx);
            }
        });
    })
    .detach();
}

/// What went wrong with an account, for the user.
pub fn describe(error: &Error, cx: &App) -> SharedString {
    match error {
        Error::Offline(details) => t_args(cx, "account-error-offline", &[("details", details)]),
        Error::Refused(details) => t_args(cx, "account-error-refused", &[("details", details)]),
        Error::Secrets(details) => t_args(cx, "account-error-keychain", &[("details", details)]),
        Error::SignedOut => t(cx, "account-error-signed-out"),
        Error::Declined => t(cx, "account-error-declined"),
        other => other.to_string().into(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn accounts_of_a_newer_version_stay_in_the_file() {
        let ada = json!({"id": "1", "kind": "personal", "email": "ada@example.org", "shared_access": false});
        let newer = json!({"id": "2", "kind": "school", "email": "ada@schule.example"});
        for (saved, readable) in [(json!([newer, ada]), 1), (json!({"later": 1}), 0), (json!([]), 0)] {
            let mut section = Section::default();
            section.set("accounts", saved.clone());
            let settings = AccountSettings::read(&section);
            assert_eq!(settings.accounts.len(), readable);
            let mut written = Section::default();
            settings.write(&mut written);
            let written: Vec<Value> = written.get("accounts").unwrap().unwrap();
            match &saved {
                Value::Array(all) => {
                    assert!(all.iter().all(|value| written.contains(value)) && written.len() == all.len())
                }
                other => assert_eq!(&written, std::slice::from_ref(other)),
            }
        }
    }
}

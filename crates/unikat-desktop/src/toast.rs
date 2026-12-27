//! Short messages in the corner of the window.
//!
//! Every view reports errors through here, so they all look the same and
//! every error also ends up in the log file. They stay until they are
//! closed.

use gpui_kit::component::WindowExt;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, AsyncApp, SharedString};

use crate::i18n::t_args;

/// Groups equal messages, so the same error is shown once.
struct ToastKey;

/// Shows an error and logs it.
pub fn error(text: impl Into<SharedString>, cx: &mut App) {
    let text = text.into();
    tracing::warn!(message = %text, "error shown to the user");
    let note = Notification::error(text.clone()).id1::<ToastKey>(text).autohide(false);
    // Waits until the current update is over, since the window may be busy
    // with it.
    cx.defer(move |cx| {
        let window = cx.active_window().or_else(|| cx.windows().first().copied());
        let shown =
            window.is_some_and(|window| window.update(cx, |_, window, cx| window.push_notification(note, cx)).is_ok());
        if !shown {
            tracing::error!("no window to show the error in");
        }
    });
}

/// What the user chose in a dialog of the system; `None` if they closed it.
/// If the dialog could not open, they hear why.
pub async fn chosen<T>(
    dialog: impl Future<Output = Result<gpui_kit::Result<Option<T>>, impl std::fmt::Display>>,
    cx: &mut AsyncApp,
) -> Option<T> {
    let error = match dialog.await {
        Ok(Ok(chosen)) => return chosen,
        Ok(Err(error)) => error.to_string(),
        Err(error) => error.to_string(),
    };
    cx.update(|cx| self::error(t_args(cx, "file-dialog-failed", &[("details", &error)]), cx));
    None
}

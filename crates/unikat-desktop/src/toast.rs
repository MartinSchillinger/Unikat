//! Short messages in the corner of the window.
//!
//! Every view reports errors through here, so they all look the same and
//! every error also ends up in the log file. They stay until they are
//! closed.

use gpui_kit::component::WindowExt;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, SharedString};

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

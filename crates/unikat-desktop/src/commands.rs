//! Keyboard shortcuts.
//!
//! Shortcuts use a modifier or a key that types nothing, so they never get in
//! the way of typing.

use gpui_kit::{App, KeyBinding, actions};

actions!(
    unikat,
    [
        /// Starts over with setting up a search.
        NewSearch,
        OpenSettings,
        CloseWindow,
        Quit,
    ]
);

/// The key context of the main window, where the shortcuts apply.
pub const CONTEXT: &str = "MainWindow";

/// "cmd" on macOS, "ctrl" elsewhere.
const fn primary(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

/// Binds the keys, and handles the commands that need no window.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(primary("cmd-n", "ctrl-n"), NewSearch, Some(CONTEXT)),
        KeyBinding::new(primary("cmd-,", "ctrl-,"), OpenSettings, Some(CONTEXT)),
        KeyBinding::new(primary("cmd-w", "ctrl-w"), CloseWindow, Some(CONTEXT)),
        KeyBinding::new(primary("cmd-q", "ctrl-q"), Quit, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

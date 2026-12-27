//! Unikat's own title bar, in the colors of the theme instead of the
//! system's.
//!
//! On Windows the bar draws minimize, maximize and close itself; the system
//! still handles them, so snapping works as usual. On macOS the traffic
//! lights stay and sit on the themed bar. On Linux the window asks for
//! client-side decorations; where the desktop insists on its own frame,
//! Unikat shows no second bar.

use gpui_kit::component::{ActiveTheme, TitleBar};
use gpui_kit::{
    AnyElement, App, Decorations, IntoElement, ParentElement, Role, Styled, TestSupportExt, TitlebarOptions, Window,
    WindowDecorations, WindowOptions, div, prelude::*,
};

use crate::i18n::t;

/// The window options for a window with Unikat's title bar.
pub fn window_options(title: gpui_kit::SharedString) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some(title), ..TitleBar::title_bar_options() }),
        window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
        ..TitleBar::window_options()
    }
}

/// Whether Unikat draws the title bar itself in this window.
fn is_drawn(window: &Window) -> bool {
    !cfg!(target_os = "linux") || matches!(window.window_decorations(), Decorations::Client { .. })
}

/// The bar across the top of the window, or nothing where the desktop draws
/// its own.
pub fn render(window: &Window, cx: &App) -> Option<AnyElement> {
    if !is_drawn(window) {
        return None;
    }
    let theme = cx.theme();
    let title = t(cx, "app-title");
    Some(
        TitleBar::new()
            .bg(theme.title_bar)
            .border_color(theme.title_bar_border)
            .child(
                div()
                    .id("window-title")
                    .role(Role::Label)
                    .test_support()
                    .aria_label(title.clone())
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(title),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_asks_for_a_themed_title_bar() {
        let options = window_options("Unikat".into());
        let titlebar = options.titlebar.unwrap();
        assert_eq!(titlebar.title.as_deref(), Some("Unikat"), "the taskbar still shows the name");
        assert!(titlebar.appears_transparent);
        assert_eq!(options.window_decorations.is_some(), cfg!(target_os = "linux"));
    }
}

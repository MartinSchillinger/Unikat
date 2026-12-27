//! The Unikat desktop app, built with GPUI.
//!
//! Views only render state and forward user actions. What decides about
//! files belongs in `unikat-core`.

pub mod a11y;
pub mod accounts;
pub mod assets;
pub mod background;
pub mod commands;
pub mod controls;
pub mod deletion;
pub mod export;
pub mod folder_picker;
pub mod format;
pub mod i18n;
pub mod language;
pub mod logging;
pub mod main_window;
pub mod previews;
pub mod rule_editor;
pub mod rule_library;
pub mod search_run;
pub mod settings_file;
pub mod theme;
pub mod title_bar;
pub mod toast;
pub mod update;

use gpui_kit::{App, AppContext, Bounds, QuitMode, WindowBounds, WindowOptions, px, size};

use main_window::MainWindow;
use settings_file::SettingsFile;

/// Window class on Linux, the name of the desktop file the packages install.
pub const APP_ID: &str = "unikat";

/// The app's identity towards the system, as in the installers.
pub const IDENTIFIER: &str = "io.github.martinschillinger.unikat";

/// Registers globals, with what the user chose in `settings`.
pub fn init(cx: &mut App, settings: &SettingsFile) {
    gpui_kit::init(cx);
    cx.set_app_identity(IDENTIFIER, "Unikat");
    cx.set_quit_mode(QuitMode::LastWindowClosed);
    cx.set_global(settings.clone());
    cx.set_global(settings.load::<theme::AppearanceSetting>());
    language::init(settings, cx);
    rule_library::init(settings, cx);
    accounts::init(settings.load(), cx);
    commands::init(cx);
}

/// Opens the window, and says in it what went wrong before there was one.
pub fn open_main_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1280.), px(860.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(main_window::MIN_SIZE),
        // Matches the installed `unikat.desktop`, so Linux desktops show the
        // Unikat icon for the window.
        app_id: Some(APP_ID.into()),
        // Unikat draws the title bar itself, in the colors of the theme.
        ..title_bar::window_options(i18n::t(cx, "app-title"))
    };
    let opening = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| MainWindow::new(window, cx)));
    cx.spawn(async move |cx| match opening.await {
        Ok(_) => {
            tracing::info!("the window is open");
            cx.update(report_problems);
            cx.update(accounts::check);
            cx.update(deletion::report_interrupted);
        }
        Err(error) => {
            // Without a window nothing is left that could end Unikat.
            tracing::error!(%error, "could not open the window");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Says once that the settings or rule sets are damaged or that Unikat crashed last time.
fn report_problems(cx: &mut App) {
    if let Some(problem) = cx.global::<SettingsFile>().clone().settle() {
        settings_file::report(&problem, cx);
    }
    rule_library::settle(cx);
    if !logging::new_crashes(&logging::default_dir()).is_empty() {
        toast::error(i18n::t(cx, "crash-last-time"), cx);
    }
}

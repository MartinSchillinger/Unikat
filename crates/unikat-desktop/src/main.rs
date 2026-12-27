// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use unikat_desktop::assets::UnikatAssets;
use unikat_desktop::logging;
use unikat_desktop::settings_file::SettingsFile;
use unikat_desktop::update::UpdateSource;

fn main() {
    // Kept until the end: dropping it writes what is left of the log.
    let _log = logging::init(&logging::default_dir());
    let settings = SettingsFile::open(SettingsFile::default_path());
    gpui_kit::application().with_assets(UnikatAssets).run(move |cx| {
        unikat_desktop::init(cx, &settings);
        if let Some(source) = UpdateSource::official() {
            cx.set_global(source);
        }
        unikat_desktop::open_main_window(cx);
    });
}

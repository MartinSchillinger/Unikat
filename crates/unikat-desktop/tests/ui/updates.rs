//! The search for updates, against a release channel on this computer.

#[path = "../common/mod.rs"]
pub(super) mod common;

use gpui_kit::TestAppContext;
use unikat_desktop::main_window::updates::Activity;
use unikat_desktop::update::{self, InstallKind, UpdateSource};

use super::TestWindow;

impl TestWindow {
    pub(super) fn activity(&self, cx: &mut TestAppContext) -> Activity {
        cx.update(|cx| self.main.read(cx).updates().read(cx).activity().clone())
    }
}

/// A release channel that offers `version` with `package`, and the source
/// that points a copy of version 0.4.0 to it. It ends with the runtime.
pub(super) fn release_channel(version: &str, package: &'static [u8]) -> (tokio::runtime::Runtime, UpdateSource) {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let server = runtime.block_on(common::server(version, package));
    let mut source = common::source(&server, "0.4.0", common::TEST_KEY);
    source.check_limit = std::time::Duration::from_secs(20);
    runtime.spawn(async move {
        let _server = server;
        std::future::pending::<()>().await
    });
    (runtime, source)
}

/// Without a source, Unikat neither looks for updates nor offers to.
#[gpui_kit::test]
fn a_copy_without_updates_says_so(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    cx.executor().advance_clock(update::CHECK_INTERVAL);
    window.click(cx, "nav-settings");
    assert_eq!(window.label(cx, "update-status"), "Diese Ausgabe von Unikat sucht nicht nach Updates.");
    assert!(!window.shows(cx, "update-check") && !window.shows(cx, "update-bar"));
}

/// A newer version shows a bar at the top. "Later" hides it, also from the
/// next check that finds the same version, until the user asks.
#[gpui_kit::test]
fn a_newer_version_is_offered(cx: &mut TestAppContext) {
    let (_runtime, source) = release_channel("0.5.0", common::PACKAGE);
    cx.update(|cx| cx.set_global(source));
    let window = TestWindow::open(cx);
    assert!(!window.shows(cx, "update-bar"));
    cx.executor().advance_clock(update::FIRST_CHECK_DELAY);
    assert_eq!(window.label(cx, "update-bar"), "Unikat 0.5.0 ist verfügbar.");
    // The test program is not an installed copy, so it opens the download page.
    assert_eq!(window.label(cx, "update-install"), "Zur Download-Seite");
    window.click(cx, "update-install");
    assert_eq!(cx.opened_url().as_deref(), Some(update::RELEASES_URL));

    window.click(cx, "update-later");
    assert!(!window.shows(cx, "update-bar"));
    cx.executor().advance_clock(update::CHECK_INTERVAL);
    assert!(!window.shows(cx, "update-bar"));
    window.click(cx, "nav-settings");
    assert_eq!(window.label(cx, "update-status"), "Unikat 0.5.0 ist verfügbar.");
    window.click(cx, "update-check");
    assert!(window.shows(cx, "update-bar"));

    // A version after that is news again.
    window.click(cx, "update-later");
    let (_runtime, newer) = release_channel("0.6.0", common::PACKAGE);
    cx.update(|cx| cx.set_global(newer));
    cx.executor().advance_clock(update::CHECK_INTERVAL);
    assert_eq!(window.label(cx, "update-bar"), "Unikat 0.6.0 ist verfügbar.");
}

#[gpui_kit::test]
fn the_settings_say_what_a_check_found(cx: &mut TestAppContext) {
    let (_runtime, source) = release_channel("0.4.0", common::PACKAGE);
    let mut unreachable = source.clone();
    unreachable.manifest = "http://127.0.0.1:9/latest.json".parse().unwrap();
    cx.update(|cx| cx.set_global(source));
    let window = TestWindow::open(cx);
    window.click(cx, "nav-settings");
    assert!(!window.shows(cx, "update-status"));
    window.click(cx, "update-check");
    assert_eq!(window.label(cx, "update-status"), "Unikat ist auf dem neuesten Stand.");
    assert!(!window.shows(cx, "update-install-settings"));

    cx.update(|cx| cx.set_global(unreachable));
    // A check that nobody asked for keeps quiet about it.
    cx.executor().advance_clock(update::FIRST_CHECK_DELAY);
    assert_eq!(window.activity(cx), Activity::UpToDate);
    window.click(cx, "update-check");
    let status = window.label(cx, "update-status");
    assert!(status.starts_with("Die Suche nach Updates hat nicht geklappt: "), "{status}");
    assert!(!window.shows(cx, "update-bar"));
}

/// A package with a wrong signature is not installed. The user sees that, and
/// can try again.
#[gpui_kit::test]
fn a_forged_update_is_not_installed(cx: &mut TestAppContext) {
    let (_runtime, source) = release_channel("0.5.0", b"Not what was signed\n");
    cx.update(|cx| cx.set_global(source));
    let window = TestWindow::open(cx);
    cx.update(|cx| {
        window.main.read(cx).updates().clone().update(cx, |updates, _| updates.kind = InstallKind::SelfUpdate)
    });
    cx.executor().advance_clock(update::FIRST_CHECK_DELAY);
    assert_eq!(window.label(cx, "update-install"), "Jetzt aktualisieren");
    for _ in 0..2 {
        window.click(cx, "update-install");
        assert!(matches!(window.activity(cx), Activity::InstallFailed(_)));
        let bar = window.label(cx, "update-bar");
        assert!(bar.starts_with("Das Update hat nicht geklappt: "), "{bar}");
        assert_eq!(window.label(cx, "update-install"), "Erneut versuchen");
    }
    // The next check finds the same version and leaves the error there.
    cx.executor().advance_clock(update::CHECK_INTERVAL);
    assert!(matches!(window.activity(cx), Activity::InstallFailed(_)));
}

#[gpui_kit::test]
fn the_offer_of_an_update_is_accessible(cx: &mut TestAppContext) {
    let (_runtime, source) = release_channel("0.5.0", common::PACKAGE);
    cx.update(|cx| cx.set_global(source));
    let window = TestWindow::open(cx);
    window.click(cx, "nav-settings");
    cx.executor().advance_clock(update::FIRST_CHECK_DELAY);
    assert!(window.shows(cx, "update-bar") && window.shows(cx, "update-install-settings"));
    window.assert_accessible(cx, "an update in the bar and the settings");
}

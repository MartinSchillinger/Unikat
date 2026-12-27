//! UI integration tests: the real window without a display, driven by
//! simulated clicks and keys.

mod common;

use std::io::{Read, Write};
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::component::WindowExt;
use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::{App, AppContext, Context, Entity, Role, TestAppContext, Window, WindowHandle, px, size};
use unikat_core::onedrive::{self, OneDrive};
use unikat_core::secrets::{MemorySecrets, SecretStore};
use unikat_desktop::accounts::{self, Status};
use unikat_desktop::i18n::I18n;
use unikat_desktop::language::{LanguageChoice, language_choice};
use unikat_desktop::main_window::updates::Activity;
use unikat_desktop::main_window::{MainWindow, Page, Step};
use unikat_desktop::settings_file::{self, SettingsFile};
use unikat_desktop::theme::{Appearance, appearance};
use unikat_desktop::update::{self, InstallKind, UpdateSource};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

struct TestWindow {
    dir: tempfile::TempDir,
    window: WindowHandle<Root>,
    main: Entity<MainWindow>,
}

impl TestWindow {
    /// Opens the window in German, with settings in a folder of its own.
    fn open(cx: &mut TestAppContext) -> Self {
        Self::open_with("{}", cx)
    }

    /// The same with these saved settings.
    fn open_with(settings: &str, cx: &mut TestAppContext) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), settings).unwrap();
        cx.update(|cx| {
            unikat_desktop::init(cx, &SettingsFile::open(dir.path().join("settings.json")));
            cx.set_global(I18n::new("de"));
        });
        let mut main = None;
        let window = cx.open_window(size(px(1100.), px(860.)), |window: &mut Window, cx: &mut Context<Root>| {
            let view = cx.new(|cx| MainWindow::new(window, cx));
            main = Some(view.clone());
            Root::new(view, window, cx)
        });
        Self { dir, window, main: main.unwrap() }
    }

    fn update<T>(&self, cx: &mut TestAppContext, work: impl FnOnce(&mut Window, &mut App) -> T) -> T {
        let result = cx.update_window(self.window.into(), |_, window, cx| {
            window.render_frame(cx);
            work(window, cx)
        });
        cx.run_until_parked();
        result.unwrap()
    }

    fn click(&self, cx: &mut TestAppContext, id: &'static str) {
        self.update(cx, |window, cx| window.click(id, cx));
    }

    fn press(&self, cx: &mut TestAppContext, key: &str) {
        self.update(cx, |window, cx| window.press(key, cx));
    }

    fn page(&self, cx: &mut TestAppContext) -> Page {
        cx.update(|cx| self.main.read(cx).page())
    }

    fn label(&self, cx: &mut TestAppContext, id: &'static str) -> String {
        self.update(cx, |window, _| window.find(id).label().unwrap_or_default().to_string())
    }

    fn activity(&self, cx: &mut TestAppContext) -> Activity {
        cx.update(|cx| self.main.read(cx).updates().read(cx).activity().clone())
    }

    fn saved(&self) -> SettingsFile {
        SettingsFile::open(self.dir.path().join("settings.json"))
    }
}

const fn primary(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

#[gpui_kit::test]
fn every_page_opens_with_a_click(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    assert_eq!(window.page(cx), Page::Search(Step::Setup));
    for (id, page) in [
        ("step-duplicates", Page::Search(Step::Duplicates)),
        ("step-folders", Page::Search(Step::Folders)),
        ("step-dry-run", Page::Search(Step::DryRun)),
        ("step-setup", Page::Search(Step::Setup)),
        ("nav-rules", Page::Rules),
        ("nav-settings", Page::Settings),
        ("new-search", Page::Search(Step::Setup)),
    ] {
        window.click(cx, id);
        assert_eq!(window.page(cx), page, "{id}");
        if id != "new-search" {
            assert_eq!(window.update(cx, |window, _| window.find(id).selected()), Some(true), "{id} is marked");
        }
    }
}

#[gpui_kit::test]
fn the_shortcuts_work_right_after_the_start(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    window.press(cx, primary("cmd-,", "ctrl-,"));
    assert_eq!(window.page(cx), Page::Settings);
    window.press(cx, primary("cmd-n", "ctrl-n"));
    assert_eq!(window.page(cx), Page::Search(Step::Setup));
}

#[gpui_kit::test]
fn the_language_changes_at_once_and_is_remembered(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    window.click(cx, "nav-settings");
    assert_eq!(window.label(cx, "nav-settings"), "Einstellungen");
    window.click(cx, "language-en");
    assert_eq!(window.label(cx, "nav-settings"), "Settings");
    assert_eq!(cx.update(|cx| language_choice(cx)).as_str(), "en");
    let saved = window.saved().load::<unikat_desktop::language::LanguageSettings>();
    assert_eq!(saved.choice, LanguageChoice::parse("en"));
}

#[gpui_kit::test]
fn the_appearance_changes_at_once_and_is_remembered(cx: &mut TestAppContext) {
    use gpui_kit::component::ActiveTheme;
    let window = TestWindow::open(cx);
    window.click(cx, "nav-settings");
    for (id, choice) in [("appearance-dark", Appearance::Dark), ("appearance-light", Appearance::Light)] {
        window.click(cx, id);
        assert_eq!(cx.update(|cx| appearance(cx)), choice);
        assert_eq!(cx.update(|cx| cx.theme().mode.is_dark()), choice == Appearance::Dark);
        assert_eq!(window.saved().load::<unikat_desktop::theme::AppearanceSetting>().appearance, choice);
    }
}

/// A choice that cannot be saved still counts, and the user hears about it.
#[gpui_kit::test]
fn a_choice_that_is_not_saved_is_reported(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    // A folder is in the way of the file.
    std::fs::remove_file(window.dir.path().join("settings.json")).unwrap();
    std::fs::create_dir(window.dir.path().join("settings.json")).unwrap();
    window.click(cx, "nav-settings");
    window.click(cx, "appearance-dark");
    assert_eq!(cx.update(|cx| appearance(cx)), Appearance::Dark);
    assert_eq!(window.update(cx, |window, cx| window.notifications(cx).len()), 1);
}

#[gpui_kit::test]
fn a_damaged_settings_file_is_reported(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    std::fs::write(window.dir.path().join("settings.json"), "{").unwrap();
    let problem = window.saved().settle().expect("the file is damaged");
    cx.update(|cx| settings_file::report(&problem, cx));
    cx.run_until_parked();
    assert_eq!(window.update(cx, |window, cx| window.notifications(cx).len()), 1);
}

/// Every control has a name for screen readers and is within reach of Tab.
#[gpui_kit::test]
fn every_page_is_accessible(cx: &mut TestAppContext) {
    let (_runtime, source) = release_channel("0.5.0", common::PACKAGE);
    cx.update(|cx| cx.set_global(source));
    let window = TestWindow::open_with(ONE_ACCOUNT, cx);
    cx.executor().advance_clock(update::FIRST_CHECK_DELAY);
    assert!(window.shows(cx, "update-bar"));
    for page in ["step-setup", "step-duplicates", "nav-rules", "nav-settings"] {
        window.click(cx, page);
        window.assert_accessible(cx, page);
    }
}

impl TestWindow {
    fn assert_accessible(&self, cx: &mut TestAppContext, page: &str) {
        const OPERABLE: &[Role] = &[Role::Button, Role::RadioButton, Role::Link, Role::Tab];
        const NAMED: &[Role] = &[
            Role::Navigation,
            Role::RadioGroup,
            Role::TabList,
            Role::Heading,
            Role::Note,
            Role::Group,
            Role::Alert,
            Role::Status,
        ];
        let mut controls = 0;
        self.update(cx, |window, _| {
            for element in window.elements().into_iter().filter(|element| element.visible()) {
                let path = format!("{page}: {:?}", element.path());
                // On Windows and macOS these buttons belong to the system.
                if path.contains("title-bar") {
                    continue;
                }
                let role = element.role().unwrap_or_else(|| panic!("no role: {path}"));
                let named = element.label().is_some_and(|label| !label.trim().is_empty());
                if OPERABLE.contains(&role) {
                    controls += 1;
                    assert!(named, "{role:?} without a name: {path}");
                    let reachable = !matches!(element.try_focused(), Ok(None)) || element.disabled() == Some(true);
                    assert!(reachable, "out of reach of Tab: {path}");
                } else if NAMED.contains(&role) {
                    assert!(named, "{role:?} without a name: {path}");
                }
            }
        });
        assert!(controls >= 3, "{page} shows only {controls} controls");
    }

    fn toasts(&self, cx: &mut TestAppContext) -> usize {
        self.update(cx, |window, cx| window.notifications(cx).len())
    }

    fn shows(&self, cx: &mut TestAppContext, id: &'static str) -> bool {
        self.update(cx, |window, _| window.try_find(id).is_some())
    }
}

// OneDrive accounts. The server at Microsoft is played by one on this
// computer, and the keychain by the memory.

const DRIVE: &str = "0d4648f06c91d9d3";
const ENTRY: &str = "onedrive/0d4648f06c91d9d3";
const ONE_ACCOUNT: &str = r#"{"onedrive": {"accounts": [
    {"id": "0d4648f06c91d9d3", "kind": "personal", "email": "ada@example.org", "shared_access": false}
]}}"#;

struct Microsoft {
    runtime: tokio::runtime::Runtime,
    server: MockServer,
    secrets: Arc<MemorySecrets>,
}

impl Microsoft {
    /// Plays Microsoft for the window from now on.
    fn connect(cx: &mut TestAppContext) -> Self {
        // The answers come from other threads.
        cx.executor().allow_parking();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = runtime.block_on(MockServer::start());
        let secrets = Arc::new(MemorySecrets::default());
        let url = |path: &str| format!("{}{path}", server.uri()).parse().unwrap();
        let app = onedrive::App::at("app-1", url("/login/"), url("/v1.0/"));
        let service = OneDrive::new(app, secrets.clone()).unwrap();
        cx.update(|cx| accounts::connect(Arc::new(service), cx));
        Self { runtime, server, secrets }
    }

    fn on(&self, verb: &str, at: &str, answer: ResponseTemplate) {
        self.runtime.block_on(Mock::given(method(verb)).and(path(at)).respond_with(answer).mount(&self.server));
    }

    fn with_account(self) -> Self {
        let ok = |body| ResponseTemplate::new(200).set_body_json(body);
        let tokens = serde_json::json!({"access_token": "access-1", "refresh_token": "refresh-1", "scope": ""});
        self.on("POST", "/login/common/oauth2/v2.0/token", ok(tokens));
        self.on("GET", "/v1.0/me/drive", ok(serde_json::json!({"id": DRIVE, "driveType": "personal"})));
        self.on("GET", "/v1.0/me", ok(serde_json::json!({"userPrincipalName": "ada@example.org"})));
        self
    }
}

#[track_caller]
fn wait_until(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("nothing happened");
}

/// Comes back from the browser with this answer from Microsoft.
fn come_back(cx: &mut TestAppContext, answer: &str) {
    wait_until(cx, |cx| cx.update(|cx| accounts::sign_in_url(cx)).is_some());
    let url = cx.update(|cx| accounts::sign_in_url(cx)).unwrap();
    assert_eq!(cx.opened_url().as_deref(), Some(url.as_str()));
    let value = |name| url.query_pairs().find(|(key, _)| key == name).unwrap().1.into_owned();
    let port = value("redirect_uri").rsplit(':').next().unwrap().parse::<u16>().unwrap();
    let mut browser = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(browser, "GET /?{answer}&state={} HTTP/1.1\r\nHost: localhost\r\n\r\n", value("state")).unwrap();
    let mut page = String::new();
    browser.read_to_string(&mut page).unwrap();
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    wait_until(cx, |cx| !cx.update(|cx| accounts::is_signing_in(cx)));
}

#[gpui_kit::test]
fn an_account_is_added_and_removed_again(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    window.click(cx, "nav-accounts");
    assert_eq!(window.page(cx), Page::Settings);
    assert!(!window.shows(cx, "account-add"), "without a registration at Microsoft nobody can sign in");

    let microsoft = Microsoft::connect(cx).with_account();
    window.click(cx, "account-add");
    assert!(window.shows(cx, "account-waiting") && !window.shows(cx, "account-add"));
    window.assert_accessible(cx, "waiting for the browser");
    come_back(cx, "code=code-1");
    let list = cx.update(|cx| accounts::list(cx));
    assert_eq!((list.len(), list[0].email.as_str()), (1, "ada@example.org"));
    assert_eq!(cx.update(|cx| accounts::status(&list[0].id, cx)), Status::SignedIn);
    assert_eq!(window.toasts(cx), 0);
    assert!(!window.shows(cx, "nav-accounts"));

    // It is there after a restart, and the settings hold no secret.
    let saved = std::fs::read_to_string(window.dir.path().join("settings.json")).unwrap();
    assert!(saved.contains("ada@example.org") && !saved.contains("refresh-1"), "{saved}");
    assert_eq!(microsoft.secrets.get(ENTRY).unwrap().as_deref(), Some("refresh-1"));

    // The same account again is no second one.
    window.click(cx, "account-add");
    window.assert_accessible(cx, "waiting with an account");
    come_back(cx, "code=code-2");
    assert_eq!(cx.update(|cx| accounts::list(cx)).len(), 1);

    window.click(cx, "account-sign-out-0d4648f06c91d9d3");
    wait_until(cx, |cx| cx.update(|cx| accounts::list(cx)).is_empty());
    assert_eq!(microsoft.secrets.get(ENTRY).unwrap(), None);
    let saved = std::fs::read_to_string(window.dir.path().join("settings.json")).unwrap();
    assert!(!saved.contains("ada@example.org"), "{saved}");
}

#[gpui_kit::test]
fn a_sign_in_can_be_called_off_or_fail(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let _microsoft = Microsoft::connect(cx);
    window.click(cx, "nav-settings");
    window.click(cx, "account-add");
    window.click(cx, "account-cancel");
    assert!(!cx.update(|cx| accounts::is_signing_in(cx)));
    assert_eq!(window.toasts(cx), 0, "the user knows");

    window.click(cx, "account-add");
    come_back(cx, "error=access_denied");
    assert_eq!(window.toasts(cx), 1);

    window.click(cx, "account-add");
    come_back(cx, "error=access_denied&error_description=AADSTS90094");
    assert_eq!(window.toasts(cx), 1, "this is shown with the accounts");
    assert!(window.shows(cx, "admin-consent"));
    window.assert_accessible(cx, "an administrator is needed");
    window.click(cx, "admin-consent-open");
    assert!(cx.opened_url().unwrap().contains("/adminconsent?client_id=app-1"));
    assert!(cx.update(|cx| accounts::list(cx)).is_empty());
}

#[gpui_kit::test]
fn an_account_that_cannot_be_checked_says_why(cx: &mut TestAppContext) {
    let window = TestWindow::open_with(ONE_ACCOUNT, cx);
    let microsoft = Microsoft::connect(cx);
    microsoft.secrets.set(ENTRY, "refresh-1").unwrap();
    let id = cx.update(|cx| accounts::list(cx)).remove(0).id;
    window.click(cx, "nav-settings");
    // The server knows nothing about signing in yet.
    cx.update(accounts::check);
    wait_until(cx, |cx| matches!(cx.update(|cx| accounts::status(&id, cx)), Status::Unreachable(_)));
    window.assert_accessible(cx, "an account that cannot be checked");
    let _microsoft = microsoft.with_account();
    window.click(cx, "account-check-0d4648f06c91d9d3");
    wait_until(cx, |cx| cx.update(|cx| accounts::status(&id, cx)) == Status::SignedIn);
    assert_eq!(window.toasts(cx), 0);
}

#[gpui_kit::test]
fn an_account_that_is_signed_out_can_sign_in_again(cx: &mut TestAppContext) {
    let window = TestWindow::open_with(ONE_ACCOUNT, cx);
    // The keychain has nothing for it.
    let microsoft = Microsoft::connect(cx).with_account();
    let id = cx.update(|cx| accounts::list(cx)).remove(0).id;
    window.click(cx, "nav-settings");
    let button = "account-sign-in-0d4648f06c91d9d3";
    assert!(!window.shows(cx, button));
    cx.update(accounts::check);
    wait_until(cx, |cx| cx.update(|cx| accounts::status(&id, cx)) == Status::SignedOut);
    window.click(cx, button);
    wait_until(cx, |cx| cx.update(|cx| accounts::sign_in_url(cx)).is_some());
    let url = cx.update(|cx| accounts::sign_in_url(cx)).unwrap();
    assert!(url.as_str().contains("login_hint=ada%40example.org"), "{url}");
    come_back(cx, "code=code-1");
    assert_eq!(cx.update(|cx| accounts::status(&id, cx)), Status::SignedIn);
    assert_eq!(microsoft.secrets.get(ENTRY).unwrap().as_deref(), Some("refresh-1"));
    assert!(!window.shows(cx, button));
}

/// A release channel that offers `version` with `package`, and the source
/// that points a copy of version 0.4.0 to it. It ends with the runtime.
fn release_channel(version: &str, package: &'static [u8]) -> (tokio::runtime::Runtime, UpdateSource) {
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

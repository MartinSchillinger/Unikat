//! UI integration tests: the real window without a display, driven by
//! simulated clicks and keys.

use gpui_kit::base::Root;
use gpui_kit::component::WindowExt;
use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::{App, AppContext, Context, Entity, Role, TestAppContext, Window, WindowHandle, px, size};
use unikat_core::rule_sets::RuleSetFile;
use unikat_desktop::i18n::I18n;
use unikat_desktop::language::{LanguageChoice, language_choice};
use unikat_desktop::main_window::{MainWindow, Page, Step};
use unikat_desktop::settings_file::{self, SettingsFile};
use unikat_desktop::theme::{Appearance, appearance};

#[path = "ui/rules.rs"]
mod rules;
#[path = "ui/setup.rs"]
mod setup;

struct TestWindow {
    dir: tempfile::TempDir,
    window: WindowHandle<Root>,
    main: Entity<MainWindow>,
}

impl TestWindow {
    /// Opens the window in German, with settings in a folder of its own.
    fn open(cx: &mut TestAppContext) -> Self {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            unikat_desktop::init(cx, &SettingsFile::open(dir.path().join("settings.json")));
            cx.set_global(I18n::new("de"));
        });
        let mut main = None;
        let window = cx.open_window(size(px(1100.), px(1400.)), |window: &mut Window, cx: &mut Context<Root>| {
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

    /// Types into a field, instead of what is there.
    fn type_into(&self, cx: &mut TestAppContext, id: &'static str, text: &str) {
        self.click(cx, id);
        self.press(cx, primary("cmd-a", "ctrl-a"));
        self.update(
            cx,
            |window, cx| if text.is_empty() { window.press("backspace", cx) } else { window.input(text, cx) },
        );
    }

    /// Chooses an entry of a menu that opens with a button.
    fn choose(&self, cx: &mut TestAppContext, id: &'static str, entry: &str) {
        self.update(cx, |window, cx| window.click(id, cx));
        self.update(cx, |window, cx| {
            let item = window.within("popup-menu").find_by_label(entry);
            let item = item.path().last().cloned().unwrap();
            window.within("popup-menu").click(item, cx);
        });
    }

    /// Presses a button of the question that is open.
    fn answer(&self, cx: &mut TestAppContext, button: &str) {
        self.update(cx, |window, cx| {
            let button = window.within("dialog").find_by_label(button);
            let button = button.path().last().cloned().unwrap();
            window.within("dialog").click(button, cx);
        });
    }

    fn shows(&self, cx: &mut TestAppContext, id: &'static str) -> bool {
        self.update(cx, |window, _| window.try_find(id).is_some())
    }

    fn is_chosen(&self, cx: &mut TestAppContext, id: &'static str) -> bool {
        self.update(cx, |window, _| window.find(id).selected()) == Some(true)
    }

    /// The saved rule sets, as another Unikat sees them.
    fn rule_sets(&self) -> RuleSetFile {
        RuleSetFile::in_folder(self.dir.path())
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
    const OPERABLE: &[Role] =
        &[Role::Button, Role::RadioButton, Role::Link, Role::Tab, Role::CheckBox, Role::TextInput];
    const NAMED: &[Role] = &[
        Role::Navigation,
        Role::RadioGroup,
        Role::TabList,
        Role::Heading,
        Role::Note,
        Role::Group,
        Role::List,
        Role::ListItem,
        Role::Alert,
    ];
    let window = TestWindow::open(cx);
    window.click(cx, "nav-rules");
    window.click(cx, "rules-new"); // the form stays open
    window.click(cx, "new-search");
    for page in ["step-setup", "step-duplicates", "nav-rules", "nav-settings"] {
        window.click(cx, page);
        let mut controls = 0;
        window.update(cx, |window, _| {
            for element in window.elements().into_iter().filter(|element| element.visible()) {
                let path = format!("{page}: {:?}", element.path());
                // On Windows and macOS these buttons belong to the system.
                if path.contains("title-bar") {
                    continue;
                }
                // The frame of a text field has the role and name of the editor
                // inside it, which looking it up by its ID tells.
                let element = match (element.role(), element.path().last().cloned()) {
                    (None, Some(id)) => window.find(id),
                    _ => element,
                };
                let role = element.role().unwrap_or_else(|| panic!("no role: {path}"));
                let named = element.label().is_some_and(|label| !label.trim().is_empty());
                if OPERABLE.contains(&role) {
                    controls += 1;
                    assert!(named, "{role:?} without a name: {path}");
                    assert!(!matches!(element.try_focused(), Ok(None)), "out of reach of Tab: {path}");
                } else if NAMED.contains(&role) {
                    assert!(named, "{role:?} without a name: {path}");
                }
            }
        });
        assert!(controls >= 3, "{page} shows only {controls} controls");
    }
}

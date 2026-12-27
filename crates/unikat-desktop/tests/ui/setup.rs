//! Setting up a search.

use std::path::{Path, PathBuf};

use unikat_core::place::{AccountId, Place, Scope};
use unikat_core::rules::{DeleteIn, Keep, RuleSet};

use super::*;

fn local(folder: &Path) -> Place {
    Place::Local { folder: folder.to_owned() }
}

/// Two folders to search, in the folder of the test.
fn folders(window: &TestWindow) -> (PathBuf, PathBuf) {
    let folders = (window.dir.path().join("Handy"), window.dir.path().join("Archiv"));
    std::fs::create_dir(&folders.0).unwrap();
    std::fs::create_dir_all(folders.1.join("2024")).unwrap();
    folders
}

fn fill(window: &TestWindow, cx: &mut TestAppContext, source: &Path, target: &Path) {
    window.type_into(cx, "source-folder", source.to_str().unwrap());
    window.type_into(cx, "target-folder", target.to_str().unwrap());
}

/// What is searched, or was searched last.
fn searched(window: &TestWindow, cx: &mut TestAppContext) -> Option<unikat_desktop::main_window::Search> {
    cx.update(|cx| window.main.read(cx).run().map(|run| run.read(cx).setup().clone()))
}

/// Presses the button and waits until the folders are looked at.
fn start(window: &TestWindow, cx: &mut TestAppContext) -> Option<unikat_desktop::main_window::Search> {
    window.click(cx, "search-start");
    searched(window, cx)
}

#[gpui_kit::test]
fn two_places_are_compared_by_the_rules_on_the_page(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (source, target) = folders(&window);
    fill(&window, cx, &source, &target);
    window.click(cx, "delete-source");
    let search = start(&window, cx).expect("the search starts");
    assert_eq!(search.scope, Scope::Two { source: local(&source), target: local(&target) });
    assert_eq!(search.rules, RuleSet { delete_in: DeleteIn::Source, ..RuleSet::new("") });
    assert_eq!(window.page(cx), Page::Search(Step::Duplicates));
    assert_eq!(window.rule_sets().read().unwrap().rule_sets, [], "a search needs no saved rules");
}

#[gpui_kit::test]
fn one_folder_is_searched_in_itself(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (source, _) = folders(&window);
    window.click(cx, "kind-one");
    assert!(!window.shows(cx, "target") && !window.shows(cx, "delete-source"));
    window.type_into(cx, "source-folder", source.to_str().unwrap());
    window.click(cx, "keep-folder");
    assert_eq!(start(&window, cx), None);
    assert!(window.shows(cx, "preferred-folder-problem"));
    window.type_into(cx, "preferred-folder", "Album");
    let search = start(&window, cx).expect("the search starts");
    assert_eq!(search.scope, Scope::One(local(&source)));
    assert_eq!(search.rules.keep, Keep::InFolder("Album".into()));
}

#[gpui_kit::test]
fn swapping_exchanges_the_places_and_not_the_rules(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (source, target) = folders(&window);
    fill(&window, cx, &source, &target);
    window.click(cx, "delete-source");
    window.click(cx, "places-swap");
    let search = start(&window, cx).expect("the search starts");
    assert_eq!(search.scope, Scope::Two { source: local(&target), target: local(&source) });
    assert_eq!(search.rules.delete_in, DeleteIn::Source);
}

#[gpui_kit::test]
fn a_place_that_cannot_be_searched_is_named(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (source, target) = folders(&window);
    assert_eq!(start(&window, cx), None);
    assert!(window.shows(cx, "source-problem") && window.shows(cx, "target-problem"));
    let file = window.dir.path().join("Bild.jpg");
    std::fs::write(&file, "x").unwrap();
    for (folder, problem) in
        [(Path::new("Bilder"), "vollständigen Pfad"), (&target.join("weg"), "gibt es nicht"), (&file, "eine Datei")]
    {
        fill(&window, cx, &source, folder);
        assert!(!window.shows(cx, "target-problem"), "typing takes the message away");
        assert_eq!(start(&window, cx), None);
        assert!(window.label(cx, "target-problem").contains(problem), "{folder:?}");
        assert!(!window.shows(cx, "source-problem"));
    }
}

#[gpui_kit::test]
fn overlapping_places_are_not_compared(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (source, target) = folders(&window);
    let inside = target.join("2024");
    for (source, target) in [(&target, &target), (&target, &inside), (&inside, &target)] {
        fill(&window, cx, source, target);
        assert_eq!(start(&window, cx), None);
        assert!(window.shows(cx, "places-overlap"));
    }
    fill(&window, cx, &source, &target);
    assert!(!window.shows(cx, "places-overlap"));
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_link_to_the_other_place_is_noticed(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (_, target) = folders(&window);
    let link = window.dir.path().join("Verknüpfung");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    fill(&window, cx, &link, &target);
    assert_eq!(start(&window, cx), None);
    assert!(window.shows(cx, "places-overlap"));
}

#[gpui_kit::test]
fn folders_are_picked_in_the_dialog_of_the_system(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (source, target) = folders(&window);
    let mut pick = |id, folder: &Path| {
        window.click(cx, id);
        let folder = folder.to_owned();
        cx.simulate_path_prompt_response(move |options| {
            assert!(options.directories && !options.files);
            Some(vec![folder])
        });
        cx.run_until_parked();
    };
    pick("source-pick", &source);
    pick("target-pick", &target);
    pick("excluded-pick", &target.join("2024"));
    pick("excluded-pick", window.dir.path());
    assert!(window.shows(cx, "excluded-folder-problem"), "it is not below a searched folder");
    let search = start(&window, cx).expect("the search starts");
    assert_eq!(search.scope, Scope::Two { source: local(&source), target: local(&target) });
    assert_eq!(search.rules.excluded, ["2024"]);
}

#[gpui_kit::test]
fn a_saved_rule_set_is_used_changed_and_saved_under_another_name(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let photos = RuleSet { delete_in: DeleteIn::Target, ..RuleSet::new("Fotos") };
    window.rule_sets().save(None, &photos).unwrap();
    window.click(cx, "nav-rules");
    window.click(cx, "new-search");
    window.choose(cx, "setup-rules", "Fotos");
    assert!(window.is_chosen(cx, "delete-target"));
    assert!(!window.shows(cx, "setup-save"), "nothing to save yet");
    window.click(cx, "delete-source");
    window.click(cx, "setup-save-as");
    window.update(cx, |window, cx| window.input("fotos", cx));
    window.press(cx, "enter");
    assert!(window.label(cx, "setup-error").contains("„fotos“"));
    window.type_into(cx, "setup-name", "Handy");
    window.click(cx, "setup-name-save");
    let phone = RuleSet { delete_in: DeleteIn::Source, name: "Handy".into(), ..photos.clone() };
    assert_eq!(window.rule_sets().read().unwrap().rule_sets, [photos, phone]);
}

/// The page with the rule sets and this one can have the same one open.
#[gpui_kit::test]
fn an_unchanged_rule_set_follows_the_other_page(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    window.rule_sets().save(None, &RuleSet::new("Fotos")).unwrap();
    window.click(cx, "step-setup");
    window.choose(cx, "setup-rules", "Fotos");
    window.click(cx, "nav-rules");
    window.click(cx, "rule-set-0");
    window.click(cx, "delete-target");
    window.click(cx, "rules-save");
    cx.update(|cx| window.main.update(cx, |main, cx| main.show(Page::Search(Step::Setup), cx)));
    assert!(window.is_chosen(cx, "delete-target"));
}

#[gpui_kit::test]
fn a_new_search_starts_over_but_not_silently(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let (source, target) = folders(&window);
    fill(&window, cx, &source, &target);
    window.click(cx, "delete-source");
    window.click(cx, "new-search");
    window.press(cx, "escape");
    assert!(window.is_chosen(cx, "delete-source"));
    window.click(cx, "new-search");
    window.answer(cx, "Änderungen verwerfen");
    assert!(window.is_chosen(cx, "delete-ask"));
    assert_eq!(start(&window, cx), None, "the folders are empty again");
}

// Places in OneDrive

const ADA: &str = "OneDrive privat · ada@example.org";

fn online(folder: &str) -> Place {
    Place::OneDrive { account: AccountId(DRIVE.into()), folder: folder.into() }
}

/// The window with one account and these folders in it: `Bilder`, `Bilder/2024`
/// and `Bilder/2025`. `a.jpg` is a file.
fn with_onedrive(settings: &str, cx: &mut TestAppContext) -> (TestWindow, Microsoft) {
    let window = TestWindow::open_with(settings, cx);
    let microsoft = Microsoft::connect(cx).with_account();
    microsoft.secrets.set(ENTRY, "refresh-1").unwrap();
    let ok = |body| ResponseTemplate::new(200).set_body_json(body);
    let folder = |id: &str, name: &str| serde_json::json!({"id": id, "name": name, "folder": {}});
    let (pictures, y2024, y2025) = (folder("d1", "Bilder"), folder("d2", "2024"), folder("d3", "2025"));
    microsoft.on("GET", "/v1.0/me/drive/root", ok(folder("top", "root")));
    microsoft.on("GET", "/v1.0/me/drive/root:/a.jpg", ok(serde_json::json!({"id": "f1", "name": "a.jpg", "file": {}})));
    microsoft.on("GET", "/v1.0/me/drive/root:/Bilder", ok(pictures.clone()));
    microsoft.on("GET", "/v1.0/me/drive/root:/bilder", ok(pictures.clone()));
    microsoft.on("GET", "/v1.0/me/drive/root:/Bilder/2024", ok(y2024.clone()));
    for (id, inside) in [("top", vec![pictures]), ("d1", vec![y2024, y2025]), ("d2", vec![])] {
        let at = format!("/v1.0/drives/{DRIVE}/items/{id}/children");
        microsoft.on("GET", &at, ok(serde_json::json!({"value": inside})));
    }
    (window, microsoft)
}

/// Presses the button and waits until the places are looked at, which takes a
/// server here.
fn start_online(window: &TestWindow, cx: &mut TestAppContext) -> Option<unikat_desktop::main_window::Search> {
    window.click(cx, "search-start");
    wait_until(cx, |cx| {
        let started = window.page(cx) != Page::Search(Step::Setup);
        started || window.update(cx, |window, _| window.find("search-start").disabled()) != Some(true)
    });
    searched(window, cx)
}

#[gpui_kit::test]
fn a_folder_is_compared_with_one_in_onedrive(cx: &mut TestAppContext) {
    let (window, _microsoft) = with_onedrive(ONE_ACCOUNT, cx);
    let (source, _) = folders(&window);
    window.type_into(cx, "source-folder", source.to_str().unwrap());
    window.choose(cx, "target-location", ADA);
    window.type_into(cx, "target-folder", "/Bilder/2024/");
    let search = start_online(&window, cx).expect("the search starts");
    assert_eq!(search.scope, Scope::Two { source: local(&source), target: online("Bilder/2024") });
}

#[gpui_kit::test]
fn each_location_keeps_its_folder(cx: &mut TestAppContext) {
    let (window, _microsoft) = with_onedrive(ONE_ACCOUNT, cx);
    let (source, _) = folders(&window);
    window.click(cx, "kind-one");
    window.type_into(cx, "source-folder", source.to_str().unwrap());
    window.choose(cx, "source-location", ADA);
    window.choose(cx, "source-location", "Dieser Rechner");
    assert_eq!(start(&window, cx).expect("the search starts").scope, Scope::One(local(&source)));
    window.click(cx, "step-setup");
    window.choose(cx, "source-location", ADA);
    window.click(cx, "search-start");
    let whole = Some(Scope::One(online("")));
    wait_until(cx, |cx| searched(&window, cx).map(|search| search.scope) == whole);
}

#[gpui_kit::test]
fn a_place_in_onedrive_that_cannot_be_searched_is_named(cx: &mut TestAppContext) {
    let (window, microsoft) = with_onedrive(ONE_ACCOUNT, cx);
    window.click(cx, "kind-one");
    window.choose(cx, "source-location", ADA);
    for (folder, problem) in [("weg", "gibt es nicht"), ("a.jpg", "eine Datei"), ("Bilder/../..", "in OneDrive liegt")]
    {
        window.type_into(cx, "source-folder", folder);
        assert!(!window.shows(cx, "source-problem"), "typing takes the message away");
        assert_eq!(start_online(&window, cx), None);
        assert!(window.label(cx, "source-problem").contains(problem), "{folder}");
    }
    window.type_into(cx, "source-folder", "Bilder");
    microsoft.runtime.block_on(microsoft.server.reset());
    microsoft.secrets.delete(ENTRY).unwrap();
    // A fresh start of Unikat, which has no token in memory.
    let microsoft = Microsoft::connect(cx).with_account();
    assert_eq!(start_online(&window, cx), None);
    assert!(window.label(cx, "source-problem").contains("abgemeldet"));
    microsoft.secrets.set(ENTRY, "refresh-1").unwrap();
    microsoft.on("GET", "/v1.0/me/drive/root:/Bilder", ResponseTemplate::new(403));
    assert_eq!(start_online(&window, cx), None);
    assert!(window.label(cx, "source-problem").contains("abgelehnt"));
}

#[gpui_kit::test]
fn an_account_without_a_registration_at_microsoft_cannot_be_searched(cx: &mut TestAppContext) {
    let window = TestWindow::open_with(ONE_ACCOUNT, cx);
    window.click(cx, "kind-one");
    window.choose(cx, "source-location", ADA);
    assert_eq!(start(&window, cx), None);
    assert!(window.label(cx, "source-problem").contains("nicht bei Microsoft registriert"));
    window.click(cx, "source-pick");
    assert!(window.shows(cx, "folder-picker-problem"));
}

#[gpui_kit::test]
fn overlapping_places_in_one_account_are_not_compared(cx: &mut TestAppContext) {
    let (window, _microsoft) = with_onedrive(ONE_ACCOUNT, cx);
    window.choose(cx, "source-location", ADA);
    window.choose(cx, "target-location", ADA);
    for (source, target) in [("", "Bilder"), ("Bilder/2024", "Bilder"), ("Bilder", "bilder")] {
        window.type_into(cx, "source-folder", source);
        window.type_into(cx, "target-folder", target);
        assert!(!window.shows(cx, "places-overlap"));
        assert_eq!(start_online(&window, cx), None);
        assert!(window.shows(cx, "places-overlap"), "{source:?} and {target:?}");
    }
}

#[gpui_kit::test]
fn a_chosen_account_that_is_removed_is_not_searched(cx: &mut TestAppContext) {
    let (window, _microsoft) = with_onedrive(ONE_ACCOUNT, cx);
    window.click(cx, "kind-one");
    window.choose(cx, "source-location", ADA);
    cx.update(|cx| accounts::sign_out(AccountId(DRIVE.into()), cx));
    wait_until(cx, |cx| cx.update(|cx| accounts::list(cx)).is_empty());
    assert!(window.label(cx, "source-problem").contains("nicht mehr da"));
    assert_eq!(start(&window, cx), None);
    assert!(window.label(cx, "source-problem").contains("Wähle einen Ordner"));
}

/// Leaving them out silently would make files look like the only copy.
#[gpui_kit::test]
fn shared_folders_need_the_right_to_them(cx: &mut TestAppContext) {
    let (window, _microsoft) = with_onedrive(ONE_ACCOUNT, cx);
    window.click(cx, "kind-one");
    window.choose(cx, "source-location", ADA);
    window.click(cx, "shared-folders");
    assert_eq!(start_online(&window, cx), None);
    assert!(window.label(cx, "source-problem").contains("Regelwerk"));
    window.click(cx, "shared-folders");
    assert!(start_online(&window, cx).is_some());
}

#[gpui_kit::test]
fn shared_folders_are_searched_with_the_right(cx: &mut TestAppContext) {
    let allowed = ONE_ACCOUNT.replace(r#""shared_access": false"#, r#""shared_access": true"#);
    let (window, _microsoft) = with_onedrive(&allowed, cx);
    window.click(cx, "kind-one");
    window.choose(cx, "source-location", ADA);
    window.click(cx, "shared-folders");
    assert!(start_online(&window, cx).expect("the search starts").rules.shared_folders);
}

#[gpui_kit::test]
fn a_folder_in_onedrive_is_picked(cx: &mut TestAppContext) {
    let (window, microsoft) = with_onedrive(ONE_ACCOUNT, cx);
    window.click(cx, "kind-one");
    window.choose(cx, "source-location", ADA);
    window.click(cx, "source-pick");
    wait_until(cx, |cx| window.shows(cx, "folder-0"));
    window.assert_accessible(cx, "choosing a folder");
    assert_eq!(window.label(cx, "folder-0"), "Bilder");
    window.click(cx, "folder-0");
    wait_until(cx, |cx| window.shows(cx, "folder-1"));
    assert_eq!(window.label(cx, "folder-1"), "2025");
    // The way back leads up again.
    window.click(cx, "folder-step-0");
    wait_until(cx, |cx| window.shows(cx, "folder-0"));
    window.click(cx, "folder-0");
    wait_until(cx, |cx| window.shows(cx, "folder-1"));
    // One that cannot be read cannot be chosen.
    window.click(cx, "folder-1");
    wait_until(cx, |cx| window.shows(cx, "folder-picker-problem"));
    window.click(cx, "folder-picker-choose");
    assert!(window.shows(cx, "folder-picker-problem"));
    window.click(cx, "folder-step-1");
    wait_until(cx, |cx| window.shows(cx, "folder-0"));
    window.click(cx, "folder-0");
    wait_until(cx, |cx| window.shows(cx, "folder-step-2") && !window.shows(cx, "folder-0"));
    let asked = |microsoft: &Microsoft| {
        let requests = microsoft.runtime.block_on(microsoft.server.received_requests()).unwrap();
        requests.iter().filter(|request| request.url.path().ends_with("/d2/children")).count()
    };
    wait_until(cx, |_| asked(&microsoft) == 1);
    wait_until(cx, |cx| window.update(cx, |window, _| window.find("folder-picker-choose").disabled()) != Some(true));
    window.click(cx, "folder-picker-choose");
    assert!(!window.shows(cx, "folder-picker-choose"));
    let search = start_online(&window, cx).expect("the search starts");
    assert_eq!(search.scope, Scope::One(online("Bilder/2024")));

    // It opens where the last one was, and calling it off changes nothing.
    window.click(cx, "step-setup");
    window.click(cx, "source-pick");
    wait_until(cx, |cx| window.shows(cx, "folder-step-2"));
    window.click(cx, "folder-step-0");
    window.click(cx, "folder-picker-cancel");
    assert_eq!(start_online(&window, cx).unwrap().scope, Scope::One(online("Bilder/2024")));
}

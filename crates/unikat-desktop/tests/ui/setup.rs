//! Setting up a search.

use std::path::{Path, PathBuf};

use unikat_core::place::{Place, Scope};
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

/// Presses the button and waits until the folders are looked at.
fn start(window: &TestWindow, cx: &mut TestAppContext) -> Option<unikat_desktop::main_window::Search> {
    window.click(cx, "search-start");
    cx.update(|cx| window.main.read(cx).search().cloned())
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

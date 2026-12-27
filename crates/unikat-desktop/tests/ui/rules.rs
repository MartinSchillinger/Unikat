//! The page with the rule sets.

use unikat_core::rules::{DeleteIn, FileKinds, Keep, RuleSet};

use super::*;

fn list(window: &TestWindow) -> Vec<RuleSet> {
    window.rule_sets().read().unwrap().rule_sets
}

/// Opens the page with one saved rule set, which is open in the form.
fn open_with_one(cx: &mut TestAppContext) -> (TestWindow, RuleSet) {
    let window = TestWindow::open(cx);
    let photos = RuleSet { min_size: 5_000, ..RuleSet::new("Fotos") };
    window.rule_sets().save(None, &photos).unwrap();
    window.click(cx, "nav-rules");
    window.click(cx, "rule-set-0");
    (window, photos)
}

#[gpui_kit::test]
fn a_rule_set_is_made_with_the_careful_choices(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    window.click(cx, "nav-rules");
    window.click(cx, "rules-new");
    window.update(cx, |window, cx| window.input("Fotos", cx)); // the name has the focus
    window.click(cx, "rules-save");
    assert_eq!(list(&window), [RuleSet::new("Fotos")]);
    assert_eq!(window.label(cx, "rule-set-0"), "Fotos");
}

#[gpui_kit::test]
fn every_rule_can_be_changed_and_is_saved(cx: &mut TestAppContext) {
    let (window, photos) = open_with_one(cx);
    window.type_into(cx, "rules-name", "Bilder");
    window.choose(cx, "files", "Bilder und Videos");
    window.choose(cx, "min-size", "1 MB");
    window.type_into(cx, "excluded-folder", "Bilder/Bildschirmfotos/");
    window.click(cx, "excluded-add");
    window.click(cx, "shared-folders");
    window.click(cx, "check-bytes");
    window.click(cx, "delete-target");
    window.click(cx, "keep-folder");
    window.type_into(cx, "preferred-folder", "Bilder/Album");
    window.click(cx, "dry-run");
    assert_eq!(list(&window), [photos], "nothing is saved unasked");
    window.click(cx, "rules-save");
    let expected = RuleSet {
        files: FileKinds::ImagesAndVideos,
        min_size: 1_000_000,
        excluded: vec!["Bilder/Bildschirmfotos".into()],
        shared_folders: true,
        onedrive_check: unikat_core::rules::OneDriveCheck::Bytes,
        delete_in: DeleteIn::Target,
        keep: Keep::InFolder("Bilder/Album".into()),
        dry_run: false,
        ..RuleSet::new("Bilder")
    };
    assert_eq!(list(&window), [expected]);
    window.click(cx, "excluded-remove-0");
    window.click(cx, "rules-save");
    assert!(list(&window)[0].excluded.is_empty());
}

#[gpui_kit::test]
fn the_form_says_what_the_rules_mean(cx: &mut TestAppContext) {
    let (window, _) = open_with_one(cx);
    window.click(cx, "delete-source");
    assert!(window.label(cx, "meaning").contains("die Kopien in der Quelle gelöscht. Die im Ziel bleiben."));
    window.click(cx, "delete-target");
    assert!(window.label(cx, "meaning").contains("die Kopien im Ziel gelöscht. Die in der Quelle bleiben."));
}

/// A folder that is typed but not added would look excluded and not be it.
#[gpui_kit::test]
fn a_typed_folder_is_never_left_out_silently(cx: &mut TestAppContext) {
    let (window, photos) = open_with_one(cx);
    window.type_into(cx, "excluded-folder", "/home/ada/Bilder");
    window.click(cx, "rules-save");
    assert!(window.shows(cx, "excluded-folder-problem"));
    assert_eq!(list(&window), [photos]);
    window.type_into(cx, "excluded-folder", "Bilder");
    window.click(cx, "rules-save");
    assert_eq!(list(&window)[0].excluded, ["Bilder"]);
}

#[gpui_kit::test]
fn what_is_missing_is_said_and_nothing_is_saved(cx: &mut TestAppContext) {
    let (window, photos) = open_with_one(cx);
    window.click(cx, "keep-folder");
    window.click(cx, "rules-save");
    assert!(window.label(cx, "rules-error").contains("bevorzugten Ordner"));
    window.click(cx, "keep-ask");
    window.type_into(cx, "rules-name", "");
    window.click(cx, "rules-save");
    assert_eq!(window.label(cx, "rules-error"), "Gib dem Regelwerk einen Namen.");
    assert_eq!(list(&window), [photos]);
}

#[gpui_kit::test]
fn a_change_from_elsewhere_is_not_overwritten(cx: &mut TestAppContext) {
    let (window, photos) = open_with_one(cx);
    window.click(cx, "delete-source");
    // Another Unikat changes it meanwhile.
    let other = RuleSet { delete_in: DeleteIn::Target, ..photos.clone() };
    window.rule_sets().save(Some(&photos), &other).unwrap();
    window.click(cx, "rules-save");
    assert!(window.label(cx, "rules-error").contains("inzwischen"));
    assert_eq!(list(&window), std::slice::from_ref(&other));
    assert!(window.is_chosen(cx, "delete-source"), "the user's own version is still there");
    // It can be kept next to the other one, or given up.
    window.click(cx, "rules-save-new");
    let mine = RuleSet { delete_in: DeleteIn::Source, name: "Fotos (2)".into(), ..photos };
    assert_eq!(list(&window), [other, mine]);
}

#[gpui_kit::test]
fn discarding_shows_what_is_saved_by_now(cx: &mut TestAppContext) {
    let (window, photos) = open_with_one(cx);
    window.click(cx, "delete-source");
    let other = RuleSet { delete_in: DeleteIn::Target, ..photos.clone() };
    window.rule_sets().save(Some(&photos), &other).unwrap();
    window.click(cx, "rules-discard");
    assert!(window.is_chosen(cx, "delete-target"));
}

#[gpui_kit::test]
fn deleting_asks_first(cx: &mut TestAppContext) {
    let (window, photos) = open_with_one(cx);
    window.click(cx, "rules-delete");
    window.press(cx, "enter"); // the careful answer has the focus
    assert_eq!(list(&window), [photos]);
    window.click(cx, "rules-delete");
    window.answer(cx, "Löschen");
    assert_eq!(list(&window), []);
    assert!(!window.shows(cx, "rules-save"));
}

#[gpui_kit::test]
fn opening_another_rule_set_asks_before_changes_are_lost(cx: &mut TestAppContext) {
    let (window, _) = open_with_one(cx);
    window.rule_sets().save(None, &RuleSet::new("Musik")).unwrap();
    window.click(cx, "nav-rules");
    window.click(cx, "delete-source");
    window.click(cx, "rule-set-1");
    window.press(cx, "escape");
    assert!(window.is_chosen(cx, "rule-set-0") && window.is_chosen(cx, "delete-source"));
    window.click(cx, "rule-set-1");
    window.answer(cx, "Änderungen verwerfen");
    assert!(window.is_chosen(cx, "rule-set-1") && window.is_chosen(cx, "delete-ask"));
}

#[gpui_kit::test]
fn a_rule_set_that_cannot_be_used_is_named(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let later = r#"{"rule_sets": [{"name": "Neu", "max_size": 5}]}"#;
    let path = window.dir.path().join("rule_sets.json");
    std::fs::write(&path, later).unwrap();
    window.click(cx, "nav-rules");
    assert!(window.label(cx, "rules-notice-0").contains("„Neu“"));
    assert!(!window.shows(cx, "rule-set-0"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), later);
}

#[gpui_kit::test]
fn a_damaged_file_is_reported_and_kept(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let path = window.dir.path().join("rule_sets.json");
    std::fs::write(&path, "{").unwrap();
    window.click(cx, "nav-rules");
    assert!(window.shows(cx, "rules-notice-0"), "no list is not an empty list");
    // At the next start.
    cx.update(|cx| {
        unikat_desktop::rule_library::init(&window.saved(), cx);
        unikat_desktop::rule_library::settle(cx);
    });
    cx.run_until_parked();
    assert_eq!(window.update(cx, |window, cx| window.notifications(cx).len()), 1);
    assert_eq!(std::fs::read_to_string(window.dir.path().join("rule_sets.damaged.json")).unwrap(), "{");
    assert!(!window.shows(cx, "rules-notice-0"));
}

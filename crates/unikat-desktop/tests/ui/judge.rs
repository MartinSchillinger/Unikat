//! Judging copies one by one, and the pictures of files.

use gpui_kit::component::ActiveTheme;
use gpui_kit::{InputEvent, KeyDownEvent, Keystroke};
use unikat_core::picture::samples::png;

use super::duplicates::{SAND, click, deleted, found, onedrive, search, search_onedrive, set_up, write};
use super::*;

/// The pictures `a.png` and `b.png` are in both folders, and `b.png` has a
/// second copy in `Archiv`. In another folder is one that is twice in `Handy`.
fn pictures(cx: &mut TestAppContext) -> TestWindow {
    let window = TestWindow::open(cx);
    let content = |color| png(300, 200, [color; 3]);
    for (path, color) in [
        ("Handy/2024/a.png", 10),
        ("Handy/2024/b.png", 200),
        ("Handy/2025/c.png", 90),
        ("Handy/2025/c (1).png", 90),
        ("Archiv/a.png", 10),
        ("Archiv/b.png", 200),
        ("Archiv/b (1).png", 200),
    ] {
        let path = window.dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content(color)).unwrap();
    }
    set_up(&window, cx);
    window.click(cx, "delete-source");
    search(&window, cx);
    window
}

fn heading(window: &TestWindow, cx: &mut TestAppContext) -> String {
    window.label(cx, "heading")
}

fn wait_for(window: &TestWindow, cx: &mut TestAppContext, id: &'static str, text: &str) {
    wait_until(cx, |cx| window.label(cx, id).contains(text));
}

#[gpui_kit::test]
fn the_keys_judge_one_picture_after_the_other(cx: &mut TestAppContext) {
    let window = pictures(cx);
    let before = deleted(&window, cx);
    assert_eq!(before, ["s:2024/a.png", "s:2024/b.png"]);
    window.click(cx, "found-judge");
    assert_eq!(window.page(cx), Page::Judge);
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 1 von 2");
    let left = window.label(cx, "judge-left");
    assert!(left.starts_with("Links behalten: Quelle. 2024. a.png, "), "{left}");
    assert!(window.label(cx, "judge-right").starts_with("Rechts behalten: Ziel. Oberster Ordner. a.png, "));
    window.assert_accessible(cx, "two pictures");
    assert!(!window.shows(cx, "nav-settings"), "the pictures have the window to themselves");

    window.press(cx, "left");
    assert_eq!(deleted(&window, cx), ["t:a.png", "s:2024/b.png"]);
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 2 von 2");
    assert_eq!(window.label(cx, ("judged", 0usize)), "a.png: Quelle");
    assert_eq!(window.label(cx, ("judged", 1usize)), "b.png: jetzt");
    // Of three copies, the chosen one meets the last one.
    assert!(window.label(cx, "judge-hint").contains("3 Kopien. Deine Wahl"));
    assert_eq!(window.label(cx, "judge-keep-all"), "Alle 3 behalten");
    window.press(cx, "right");
    assert!(window.label(cx, "judge-hint").contains("rechts die letzte"));
    assert!(window.label(cx, "judge-left").contains("Ziel. Oberster Ordner. b (1).png"));
    assert!(window.label(cx, "judge-right").contains("Ziel. Oberster Ordner. b.png"));
    window.press(cx, "right");
    assert_eq!(deleted(&window, cx), ["t:a.png", "s:2024/b.png", "t:b (1).png"]);
    assert_eq!(heading(&window, cx), "Fertig");
    let summary = window.label(cx, "judge-summary");
    assert!(summary.contains("1 bleibt in der Quelle, 1 bleibt im Ziel. Gelöscht wird erst"), "{summary}");
    window.assert_accessible(cx, "everything is judged");
    window.press(cx, "right");
    assert_eq!(deleted(&window, cx).len(), 3, "nothing is left to judge");

    // Back to the start, and everything is as it was.
    for _ in 0..3 {
        window.press(cx, "z");
    }
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 1 von 2");
    assert_eq!(deleted(&window, cx), before);
    window.press(cx, "z");
    window.press(cx, "s");
    window.press(cx, "b");
    assert_eq!(deleted(&window, cx), [""; 0]);
    assert!(window.label(cx, "judge-summary").contains("1 bleibt mit allen Kopien, 1 ist noch offen"));
    window.click(cx, "judge-dry-run");
    assert_eq!(window.page(cx), Page::Search(Step::DryRun));
    for file in ["Handy/2024/a.png", "Handy/2024/b.png", "Archiv/a.png", "Archiv/b.png", "Archiv/b (1).png"] {
        assert!(window.dir.path().join(file).exists(), "nothing was deleted: {file}");
    }
}

#[gpui_kit::test]
fn the_mouse_judges_too(cx: &mut TestAppContext) {
    let window = pictures(cx);
    window.click(cx, "found-judge");
    window.click(cx, "judge-left");
    assert_eq!(deleted(&window, cx), ["t:a.png", "s:2024/b.png"]);
    // The keys still work after a click, and Enter presses what has the focus.
    window.press(cx, "z");
    window.click(cx, "judge-keep-right");
    window.click(cx, "judge-undo");
    window.click(cx, "judge-skip");
    window.click(cx, "judge-keep-all");
    assert_eq!(deleted(&window, cx), [""; 0]);
    window.click(cx, "judge-undo");
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 2 von 2");
    window.press(cx, "escape");
    assert_eq!(window.page(cx), Page::Search(Step::Duplicates));
    // What was skipped is still to decide, and it comes again.
    window.click(cx, "found-judge");
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 1 von 2");
}

/// Otherwise pictures would be judged that nobody has seen.
#[gpui_kit::test]
fn a_key_that_is_held_down_judges_once(cx: &mut TestAppContext) {
    let window = pictures(cx);
    window.click(cx, "found-judge");
    window.press(cx, "right");
    let held =
        KeyDownEvent { keystroke: Keystroke::parse("right").unwrap(), is_held: true, prefer_character_input: false };
    window.update(cx, |window, cx| {
        window.dispatch_event(held.to_platform_input(), cx);
    });
    window.press(cx, "ctrl-right");
    assert!(window.label(cx, "judge-hint").contains("Deine Wahl tritt danach"), "still at the first two of three");
}

#[gpui_kit::test]
fn what_is_decided_already_is_not_asked_again(cx: &mut TestAppContext) {
    let window = pictures(cx);
    click(&window, cx, "copy-0-1");
    window.click(cx, "found-judge");
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 1 von 1");
    assert!(window.label(cx, "judge-left").contains("b.png"));
    window.press(cx, "left");
    window.press(cx, "left");
    // The other folder has something to decide.
    assert_eq!(window.label(cx, "judge-next-folder"), "Weiter mit „2025“");
    window.click(cx, "judge-next-folder");
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 1 von 1");
    // Both are in the source.
    assert!(window.label(cx, "judge-left").contains("Quelle. 2025. c (1).png"));
    assert!(window.label(cx, "judge-right").contains("Quelle. 2025. c.png"));
    window.press(cx, "left");
    assert!(!window.shows(cx, "judge-next-folder"));
    window.click(cx, "judge-back");
    // With everything decided, the user can go through it once more.
    window.click(cx, "found-all");
    window.click(cx, ("found-folder", 0usize));
    window.click(cx, "found-judge");
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 1 von 2");
}

#[gpui_kit::test]
fn the_window_is_dark_only_for_the_pictures(cx: &mut TestAppContext) {
    let window = pictures(cx);
    window.click(cx, "nav-settings");
    window.click(cx, "appearance-light");
    window.click(cx, "nav-search");
    let is_dark = |cx: &mut TestAppContext| cx.update(|cx| cx.theme().mode.is_dark());
    assert!(!is_dark(cx));
    window.click(cx, "found-judge");
    assert!(is_dark(cx));
    // The shortcuts of the window lead out, too.
    window.press(cx, primary("cmd-,", "ctrl-,"));
    assert_eq!((window.page(cx), is_dark(cx)), (Page::Settings, false));
    assert_eq!(cx.update(|cx| appearance(cx)), Appearance::Light);
}

#[gpui_kit::test]
fn one_folder_has_no_sides_to_judge(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    write(&window, &[("Handy/a.txt", "sand"), ("Handy/Kopie/a.txt", "sand")]);
    window.click(cx, "kind-one");
    window.type_into(cx, "source-folder", window.dir.path().join("Handy").to_str().unwrap());
    search(&window, cx);
    window.click(cx, "found-judge");
    assert_eq!(heading(&window, cx), "Welche bleibt? Datei 1 von 1");
    let left = window.label(cx, "judge-left");
    assert!(left.starts_with("Links behalten: Kopie. a.txt") && left.ends_with("nicht anzeigen."), "{left}");
    window.assert_accessible(cx, "files that are no pictures");
    window.press(cx, "right");
    assert_eq!(deleted(&window, cx), ["s:Kopie/a.txt"]);
    assert_eq!(window.label(cx, ("judged", 0usize)), "a.txt: gewählt");
    assert!(window.label(cx, "judge-summary").contains("Von 1 bleibt eine Kopie."));
}

#[gpui_kit::test]
fn a_result_that_was_carried_out_is_not_judged(cx: &mut TestAppContext) {
    let window = found(cx);
    let run = cx.update(|cx| window.main.read(cx).run().unwrap().clone());
    assert!(window.shows(cx, "found-judge"));
    cx.update(|cx| run.update(cx, |run, cx| run.lock(cx)));
    assert!(!window.shows(cx, "found-judge"));
}

/// The user must not take another picture for the one that was found.
#[gpui_kit::test]
fn a_file_that_changed_or_cannot_be_shown_is_said(cx: &mut TestAppContext) {
    let window = pictures(cx);
    // The list has shown its picture already, but a small one.
    std::fs::write(window.dir.path().join("Handy/2024/a.png"), png(300, 200, [1, 2, 3])).unwrap();
    window.click(cx, "found-judge");
    wait_for(&window, cx, "judge-left", "seit der Suche geändert");
    wait_until(cx, |cx| !window.label(cx, "judge-right").contains("wird geladen"));
    assert!(window.label(cx, "judge-right").ends_with(". "), "this one is shown");

    // `found` has files that are called pictures but are none.
    let window = found(cx);
    window.click(cx, "found-judge");
    wait_for(&window, cx, "judge-left", "kann Unikat nicht anzeigen");
    // Judging works all the same. There are three copies of the first.
    window.press(cx, "right");
    window.press(cx, "right");
    assert_eq!(heading(&window, cx), "Welches bleibt? Bild 2 von 2");
}

#[gpui_kit::test]
fn pictures_in_onedrive_load_without_a_download(cx: &mut TestAppContext) {
    let (window, microsoft) = onedrive(&[("a.jpg", "sand", SAND), ("b.jpg", "sand", SAND)], cx);
    let at = |name: &str, size: &str| format!("/v1.0/drives/{DRIVE}/items/{name}/thumbnails/0/{size}/content");
    let picture = || ResponseTemplate::new(200).set_body_bytes(png(300, 200, [9; 3]));
    microsoft.on("GET", &at("a.jpg", "medium"), picture());
    microsoft.on("GET", &at("a.jpg", "c1600x1600"), picture());
    let refused = Mock::given(path(at("b.jpg", "c1600x1600"))).respond_with(ResponseTemplate::new(403));
    microsoft.runtime.block_on(refused.up_to_n_times(1).with_priority(1).mount(&microsoft.server));
    microsoft.on("GET", &at("b.jpg", "c1600x1600"), picture());
    search_onedrive(&window, cx);
    search(&window, cx);
    window.click(cx, "found-judge");
    wait_for(&window, cx, "judge-right", "lässt sich nicht laden: Microsoft hat abgelehnt");
    window.assert_accessible(cx, "a picture that could not be loaded");
    window.click(cx, ("judge-right", 1usize));
    wait_until(cx, |cx| window.label(cx, "judge-right").ends_with(". "));
    let requests = microsoft.runtime.block_on(microsoft.server.received_requests()).unwrap();
    let of_files = requests.iter().filter(|request| request.url.path().ends_with(".jpg/content"));
    assert_eq!(of_files.count(), 0);
}

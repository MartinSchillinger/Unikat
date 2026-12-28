//! Searching, and deciding about what was found.

use base64::Engine;
use unikat_core::compare::Comparison;
use unikat_core::place::Side;
use unikat_core::quick_xor::QuickXor;
use wiremock::matchers::path_regex;

use super::*;

/// Writes files below the folder of the test, each as its path and content.
pub(super) fn write(window: &TestWindow, files: &[(&str, &str)]) {
    for (path, content) in files {
        let path = window.dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

/// Sets up a comparison of the folders `Handy` and `Archiv`.
pub(super) fn set_up(window: &TestWindow, cx: &mut TestAppContext) {
    for (id, folder) in [("source-folder", "Handy"), ("target-folder", "Archiv")] {
        window.type_into(cx, id, window.dir.path().join(folder).to_str().unwrap());
    }
}

pub(super) fn search(window: &TestWindow, cx: &mut TestAppContext) {
    window.click(cx, "search-start");
    wait_until(cx, |cx| window.shows(cx, "found-show"));
}

pub(super) fn result<T>(window: &TestWindow, cx: &mut TestAppContext, read: impl FnOnce(&Comparison) -> T) -> T {
    cx.update(|cx| read(&window.main.read(cx).run().unwrap().read(cx).finished().unwrap().comparison))
}

/// What would be deleted, by side and path.
pub(super) fn deleted(window: &TestWindow, cx: &mut TestAppContext) -> Vec<String> {
    let side = |side| if side == Side::Source { "s" } else { "t" };
    result(window, cx, |found| {
        let files = found.plan().deletions().iter().map(|deletion| deletion.file().clone()).collect::<Vec<_>>();
        files.into_iter().map(|file| format!("{}:{}", side(file.side), file.entry.path)).collect()
    })
}

pub(super) fn click(window: &TestWindow, cx: &mut TestAppContext, id: &str) {
    window.click(cx, gpui_kit::SharedString::from(id.to_owned()));
}

pub(super) fn label(window: &TestWindow, cx: &mut TestAppContext, id: &str) -> String {
    window.label(cx, gpui_kit::SharedString::from(id.to_owned()))
}

/// `Handy` and `Archiv` have two contents in common. A third one is twice in
/// `Handy`.
pub(super) fn found(cx: &mut TestAppContext) -> TestWindow {
    let window = TestWindow::open(cx);
    write(
        &window,
        &[
            ("Handy/2024/strand.jpg", "sand"),
            ("Handy/2024/berg.jpg", "snow"),
            ("Handy/2025/see.jpg", "a lake"),
            ("Handy/2025/see (1).jpg", "a lake"),
            ("Archiv/Urlaub/strand.jpg", "sand"),
            ("Archiv/Urlaub/gipfel.jpg", "snow"),
            ("Archiv/Kopien/gipfel.jpg", "snow"),
        ],
    );
    set_up(&window, cx);
    window.click(cx, "delete-source");
    search(&window, cx);
    window
}

#[gpui_kit::test]
fn a_search_shows_the_duplicates_by_folder(cx: &mut TestAppContext) {
    let window = found(cx);
    assert_eq!(window.page(cx), Page::Search(Step::Duplicates));
    assert_eq!(window.label(cx, "heading"), "Handy und Archiv");
    assert_eq!(window.label(cx, "nav-search"), "Handy und Archiv");
    assert_eq!(window.label(cx, "found-redundant"), "18 B doppelt belegt");
    assert_eq!(window.label(cx, "found-all"), "Alle Duplikate 3");
    assert_eq!(window.label(cx, "found-open"), "Zu entscheiden 1");
    assert_eq!(window.label(cx, "found-unchecked"), "Nicht geprüft 0");
    assert_eq!(window.label(cx, ("found-folder", 0usize)), "Quelle: 2024. 2 doppelt, 12 B");
    assert_eq!(window.label(cx, "found-folder-title"), "2024");
    // By path: `berg.jpg`, `strand.jpg`, and the lake in the other folder.
    assert!(window.label(cx, ("found-row", 0usize)).starts_with("berg.jpg, 4 B"));
    assert!(label(&window, cx, "copy-0-0").starts_with("Quelle, 2024, "));
    assert!(label(&window, cx, "copy-0-0").ends_with(": Papierkorb") || !has_trash(&window, cx));
    // The name is only there where it is another one.
    assert!(label(&window, cx, "copy-0-1").starts_with("Ziel, Kopien/gipfel.jpg, "));
    assert!(label(&window, cx, "copy-1-1").starts_with("Ziel, Urlaub, "));
    assert!(label(&window, cx, "copy-1-1").ends_with(": Bleibt"));
    window.assert_accessible(cx, "duplicates");
    window.click(cx, ("found-folder", 1usize));
    assert!(label(&window, cx, "copy-2-0").ends_with(": Behalten?"));
    assert!(window.label(cx, ("found-row", 2usize)).contains("keine Regel"));
    window.click(cx, "found-unchecked");
    assert_eq!(window.label(cx, "found-nothing"), "Unikat hat alles geprüft.");
    window.click(cx, "found-all");
    window.click(cx, "found-dry-run");
    assert_eq!(window.page(cx), Page::Search(Step::DryRun));
}

fn has_trash(window: &TestWindow, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| {
        let run = window.main.read(cx).run().unwrap().read(cx);
        run.finished().unwrap().search.storage(Side::Source).unwrap().has_trash()
    })
}

#[gpui_kit::test]
fn a_click_keeps_a_copy_and_one_always_stays(cx: &mut TestAppContext) {
    let window = found(cx);
    assert_eq!(deleted(&window, cx), ["s:2024/berg.jpg", "s:2024/strand.jpg"]);
    // Three copies: only this one stays.
    click(&window, cx, "copy-0-0");
    assert_eq!(deleted(&window, cx), ["t:Kopien/gipfel.jpg", "t:Urlaub/gipfel.jpg", "s:2024/strand.jpg"]);
    assert!(window.label(cx, ("found-row", 0usize)).contains("Von dir entschieden"));
    window.assert_accessible(cx, "a duplicate the user decided");
    click(&window, cx, "copy-0-0");
    assert_eq!(deleted(&window, cx).len(), 3, "a second click changes nothing");
    click(&window, cx, "also-0-2");
    assert_eq!(deleted(&window, cx), ["t:Kopien/gipfel.jpg", "s:2024/strand.jpg"]);
    click(&window, cx, "keep-all-0");
    assert_eq!(deleted(&window, cx), ["s:2024/strand.jpg"]);
    assert!(!window.shows(cx, gpui_kit::SharedString::from("keep-all-0")));
    click(&window, cx, "reset-0");
    assert_eq!(deleted(&window, cx), ["s:2024/berg.jpg", "s:2024/strand.jpg"]);
    // Nothing was touched so far.
    for file in ["Handy/2024/berg.jpg", "Archiv/Kopien/gipfel.jpg", "Archiv/Urlaub/gipfel.jpg"] {
        assert!(window.dir.path().join(file).exists());
    }
}

/// Otherwise a wrong click could not be put right.
#[gpui_kit::test]
fn what_was_just_decided_stays_in_the_list(cx: &mut TestAppContext) {
    let window = found(cx);
    window.click(cx, "found-open");
    assert_eq!(window.label(cx, ("found-folder", 1usize)), "Quelle: 2025. 1 zu entscheiden");
    assert!(!window.shows(cx, ("found-folder", 0usize)));
    click(&window, cx, "copy-2-1");
    assert_eq!(window.label(cx, "found-open"), "Zu entscheiden 0");
    assert_eq!(deleted(&window, cx).last().unwrap(), "s:2025/see (1).jpg");
    click(&window, cx, "copy-2-0");
    assert_eq!(deleted(&window, cx).last().unwrap(), "s:2025/see.jpg");
    window.click(cx, "found-all");
    window.click(cx, "found-open");
    assert_eq!(window.label(cx, "found-nothing"), "Es ist nichts zu entscheiden.");
}

#[gpui_kit::test]
fn folders_are_filtered_by_name(cx: &mut TestAppContext) {
    let window = found(cx);
    window.type_into(cx, "found-folder-filter", "2025");
    assert!(!window.shows(cx, ("found-folder", 0usize)) && window.shows(cx, ("found-folder", 1usize)));
    assert_eq!(window.label(cx, "found-folder-title"), "2025");
    window.type_into(cx, "found-folder-filter", "Harz");
    assert!(!window.shows(cx, ("found-folder", 1usize)) && !window.shows(cx, "found-folder-title"));
    window.assert_accessible(cx, "no folder fits");
    window.type_into(cx, "found-folder-filter", "");
    assert_eq!(window.label(cx, "found-folder-title"), "2024");
}

#[gpui_kit::test]
fn one_folder_has_no_sides(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    write(&window, &[("Handy/a.jpg", "sand"), ("Handy/Kopie/a.jpg", "sand")]);
    window.click(cx, "kind-one");
    window.type_into(cx, "source-folder", window.dir.path().join("Handy").to_str().unwrap());
    search(&window, cx);
    assert_eq!(window.label(cx, "heading"), "Handy");
    // The first copy is `Kopie/a.jpg`, by path.
    assert_eq!(window.label(cx, ("found-folder", 0usize)), "Kopie. 1 doppelt, 4 B");
    assert!(label(&window, cx, "copy-0-1").starts_with("Oberster Ordner, "));
    window.assert_accessible(cx, "duplicates in one folder");
}

#[gpui_kit::test]
fn a_new_search_does_not_silently_lose_decisions(cx: &mut TestAppContext) {
    let window = found(cx);
    // Without a decision, it just starts.
    std::fs::remove_file(window.dir.path().join("Archiv/Kopien/gipfel.jpg")).unwrap();
    window.click(cx, "search-again");
    wait_until(cx, |cx| window.shows(cx, "found-show"));
    assert_eq!(window.label(cx, "found-redundant"), "14 B doppelt belegt");
    click(&window, cx, "copy-0-0");
    window.click(cx, "search-again");
    window.press(cx, "escape");
    assert_eq!(deleted(&window, cx), ["t:Urlaub/gipfel.jpg", "s:2024/strand.jpg"]);
    window.click(cx, "step-setup");
    window.click(cx, "search-start");
    window.answer(cx, "Suche starten");
    wait_until(cx, |cx| window.shows(cx, "found-show"));
    assert_eq!(deleted(&window, cx), ["s:2024/berg.jpg", "s:2024/strand.jpg"]);
}

#[gpui_kit::test]
fn a_result_that_was_carried_out_cannot_be_changed(cx: &mut TestAppContext) {
    let window = found(cx);
    let run = cx.update(|cx| window.main.read(cx).run().unwrap().clone());
    cx.update(|cx| run.update(cx, |run, cx| run.lock(cx)));
    assert!(window.shows(cx, "found-locked"));
    click(&window, cx, "copy-0-0");
    assert_eq!(deleted(&window, cx), ["s:2024/berg.jpg", "s:2024/strand.jpg"]);
    window.assert_accessible(cx, "a locked result");
}

#[gpui_kit::test]
fn nothing_found_is_said(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    write(&window, &[("Handy/a.jpg", "sand"), ("Archiv/b.jpg", "rain")]);
    window.click(cx, "step-duplicates");
    assert!(window.label(cx, "empty").contains("Starte zuerst"));
    window.click(cx, "step-setup");
    set_up(&window, cx);
    search(&window, cx);
    assert_eq!(window.label(cx, "found-nothing"), "Unikat hat keine Duplikate gefunden.");
    window.assert_accessible(cx, "nothing found");
}

#[gpui_kit::test]
fn a_misspelled_exclusion_is_named(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    write(&window, &[("Handy/a.jpg", "sand"), ("Archiv/a.jpg", "sand")]);
    set_up(&window, cx);
    window.type_into(cx, "excluded-folder", "Privtes");
    window.click(cx, "excluded-add");
    search(&window, cx);
    assert!(window.label(cx, "found-unknown-exclusions").contains("Privtes"));
}

#[gpui_kit::test]
fn one_file_with_two_names_is_not_offered_for_deleting(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    write(&window, &[("Handy/a.jpg", "sand"), ("Archiv/b.jpg", "rain")]);
    std::fs::hard_link(window.dir.path().join("Handy/a.jpg"), window.dir.path().join("Archiv/a.jpg")).unwrap();
    set_up(&window, cx);
    window.click(cx, "delete-source");
    search(&window, cx);
    assert_eq!(window.label(cx, ("found-folder", 0usize)), "Quelle: Oberster Ordner. Nichts zu löschen");
    assert!(window.label(cx, ("found-row", 0usize)).contains("ein und dieselbe Datei"));
    click(&window, cx, "copy-0-0");
    assert_eq!(deleted(&window, cx), [""; 0]);
}

/// A file in use or without permission is no reason to call others missing.
#[cfg(unix)]
#[gpui_kit::test]
fn what_was_not_checked_is_listed_with_its_reason(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    write(&window, &[("Handy/a.jpg", "sand"), ("Archiv/a.jpg", "sand")]);
    std::os::unix::fs::symlink("a.jpg", window.dir.path().join("Handy/link.jpg")).unwrap();
    set_up(&window, cx);
    search(&window, cx);
    assert_eq!(window.label(cx, "found-unchecked"), "Nicht geprüft 1");
    window.click(cx, "found-unchecked");
    let label = window.label(cx, ("unchecked", 0usize));
    assert_eq!(label, "link.jpg, Quelle: Oberster Ordner. Verknüpfung, der Unikat nicht folgt");
    window.assert_accessible(cx, "unchecked files");
}

#[gpui_kit::test]
fn a_place_that_goes_before_the_search_is_reported(cx: &mut TestAppContext) {
    let window = found(cx);
    std::fs::rename(window.dir.path().join("Handy"), window.dir.path().join("weg")).unwrap();
    window.click(cx, "search-again");
    wait_until(cx, |cx| window.shows(cx, "search-failed"));
    assert!(window.label(cx, "search-failed").contains("konnte nicht starten"));
    window.assert_accessible(cx, "a search that failed");
    std::fs::rename(window.dir.path().join("weg"), window.dir.path().join("Handy")).unwrap();
    window.click(cx, "search-again");
    wait_until(cx, |cx| window.shows(cx, "found-show"));
}

// Places in OneDrive

/// OneDrive with these files at its top, each as its name, content and the
/// checksum it tells.
pub(super) fn onedrive(files: &[(&str, &str, &str)], cx: &mut TestAppContext) -> (TestWindow, Microsoft) {
    let window = TestWindow::open_with(ONE_ACCOUNT, cx);
    let microsoft = Microsoft::connect(cx).with_account();
    microsoft.secrets.set(ENTRY, "refresh-1").unwrap();
    let ok = |body| ResponseTemplate::new(200).set_body_json(body);
    microsoft.on("GET", "/v1.0/me/drive/root", ok(serde_json::json!({"id": "top", "name": "root", "folder": {}})));
    let items: Vec<_> = files.iter().map(|(name, content, sum)| item(name, content, sum)).collect();
    for (item, (name, content, _)) in items.iter().zip(files) {
        let at = format!("/v1.0/drives/{DRIVE}/items/{name}");
        microsoft.on("GET", &at, ok(item.clone()));
        microsoft.on("GET", &format!("{at}/content"), ResponseTemplate::new(200).set_body_string(*content));
    }
    microsoft.on("GET", TOP, ok(serde_json::json!({"value": items})));
    (window, microsoft)
}

const TOP: &str = "/v1.0/drives/0d4648f06c91d9d3/items/top/children";

fn item(name: &str, content: &str, sum: &str) -> serde_json::Value {
    serde_json::json!({
        "id": name, "name": name, "size": content.len(), "eTag": "1",
        "file": {"hashes": {"quickXorHash": sum}},
        "lastModifiedDateTime": "2024-07-01T12:00:00Z",
    })
}

/// Checksums of files that are only online can be anything.
pub(super) const SAND: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAA=";

pub(super) fn search_onedrive(window: &TestWindow, cx: &mut TestAppContext) {
    window.click(cx, "kind-one");
    window.choose(cx, "source-location", "OneDrive privat · ada@example.org");
}

#[gpui_kit::test]
fn a_running_search_can_be_called_off(cx: &mut TestAppContext) {
    let (window, microsoft) = onedrive(&[], cx);
    microsoft.runtime.block_on(microsoft.server.reset());
    let microsoft = microsoft.with_account();
    let top = serde_json::json!({"id": "top", "name": "root", "folder": {}});
    microsoft.on("GET", "/v1.0/me/drive/root", ResponseTemplate::new(200).set_body_json(top));
    let slow = ResponseTemplate::new(200).set_delay(std::time::Duration::from_secs(60));
    microsoft.on("GET", TOP, slow);
    search_onedrive(&window, cx);
    window.click(cx, "search-start");
    wait_until(cx, |cx| window.shows(cx, "searching"));
    window.assert_accessible(cx, "a running search");
    // The rest of Unikat stays usable meanwhile.
    window.click(cx, "nav-settings");
    window.click(cx, "nav-search");
    window.click(cx, "search-cancel");
    assert_eq!(window.page(cx), Page::Search(Step::Setup));
    assert!(cx.update(|cx| window.main.read(cx).run().is_none()));
    assert!(!window.shows(cx, "nav-search"));
}

#[gpui_kit::test]
fn an_incomplete_list_is_no_complete_result(cx: &mut TestAppContext) {
    let (window, microsoft) = onedrive(&[("a.jpg", "sand", SAND), ("b.jpg", "sand", SAND)], cx);
    let mut list = serde_json::json!({"value": [item("a.jpg", "sand", SAND), item("b.jpg", "sand", SAND)]});
    // The rest of the list would be at another server.
    list["@odata.nextLink"] = "https://example.org/rest".into();
    microsoft.runtime.block_on(microsoft.server.reset());
    let microsoft = microsoft.with_account();
    let ok = |body| ResponseTemplate::new(200).set_body_json(body);
    microsoft.on("GET", "/v1.0/me/drive/root", ok(serde_json::json!({"id": "top", "name": "root", "folder": {}})));
    microsoft.on("GET", TOP, ok(list));
    search_onedrive(&window, cx);
    search(&window, cx);
    let label = window.label(cx, "found-incomplete-0");
    assert!(label.contains("OneDrive privat") && label.contains("nicht vollständig"), "{label}");
}

/// Two contents of one size that share the checksum of OneDrive, and that
/// checksum.
fn colliding() -> (String, String, String) {
    // Bytes that are 160 apart go into the same place of the checksum.
    let mut bytes = [b'x'; 200];
    (bytes[20], bytes[180]) = (b'a', b'b');
    let one = String::from_utf8(bytes.to_vec()).unwrap();
    bytes.swap(20, 180);
    let other = String::from_utf8(bytes.to_vec()).unwrap();
    let sum = |content: &str| {
        let mut sum = QuickXor::new();
        sum.update(content.as_bytes());
        base64::engine::general_purpose::STANDARD.encode(sum.finish())
    };
    assert_eq!(sum(&one), sum(&other));
    let sum = sum(&one);
    (one, other, sum)
}

#[gpui_kit::test]
fn files_are_downloaded_only_after_the_user_agreed(cx: &mut TestAppContext) {
    let (one, other, sum) = colliding();
    let files = [("a.jpg", &*one, &*sum), ("b.jpg", &*one, &*sum), ("c.jpg", &*other, &*sum)];
    let (window, microsoft) = onedrive(&files, cx);
    let downloads = |microsoft: &Microsoft| {
        let requests = microsoft.runtime.block_on(microsoft.server.received_requests()).unwrap();
        let is_file = |path: &str| path.ends_with("/content") && !path.contains("/thumbnails/");
        requests.iter().filter(|request| is_file(request.url.path())).count()
    };
    let copies = |window: &TestWindow, cx: &mut TestAppContext| {
        result(window, cx, |found| found.duplicates().iter().map(|d| d.copies().len()).collect::<Vec<_>>())
    };
    search_onedrive(&window, cx);
    window.click(cx, "check-bytes");
    search(&window, cx);
    assert!(window.label(cx, "found-download").contains("3 Dateien mit 600 B"));
    assert!(window.label(cx, ("found-row", 0usize)).contains("Noch nicht Byte für Byte"));
    window.assert_accessible(cx, "before the download");
    assert_eq!((downloads(&microsoft), copies(&window, cx)), (0, vec![3]));
    window.click(cx, "found-download-start");
    wait_until(cx, |cx| !cx.update(|cx| window.main.read(cx).run().unwrap().read(cx).is_confirming()));
    assert!(!window.shows(cx, "found-download"));
    assert_eq!((downloads(&microsoft), copies(&window, cx)), (3, vec![2]));
    assert_eq!(window.label(cx, "found-unchecked"), "Nicht geprüft 0");
    assert!(label(&window, cx, "copy-0-0").ends_with(": Behalten?"));
}

#[gpui_kit::test]
fn comparing_byte_by_byte_can_be_stopped(cx: &mut TestAppContext) {
    let (window, microsoft) = onedrive(&[("a.jpg", "sand", SAND), ("b.jpg", "sand", SAND)], cx);
    let slow = ResponseTemplate::new(200).set_delay(std::time::Duration::from_secs(60));
    let content = Mock::given(path_regex("/content$")).respond_with(slow).with_priority(1);
    microsoft.runtime.block_on(content.mount(&microsoft.server));
    search_onedrive(&window, cx);
    window.click(cx, "check-bytes");
    search(&window, cx);
    window.click(cx, "found-download-start");
    assert!(window.shows(cx, "found-download-stop"));
    window.assert_accessible(cx, "comparing byte by byte");
    window.click(cx, "found-download-stop");
    assert!(window.shows(cx, "found-download-start"), "the user can try again");
    assert_eq!(deleted(&window, cx), [""; 0]);
    assert_eq!(result(&window, cx, |found| found.duplicates().len()), 1);
}

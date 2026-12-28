//! Comparing folders, finding one on the other side, and copying and moving
//! what is missing. All files here are in the memory.

use jiff::Timestamp;
use unikat_core::rules::RuleSet;
use unikat_core::run::{Outcome, State};
use unikat_core::storage::memory::MemoryStorage;
use unikat_core::storage::{Reason, Unchecked};

use super::dry_run::{asks, logs, question, rules, show_result, wait_for_the_end};
use super::duplicates::{click, label};
use super::*;

fn storage(files: &[(&str, &str)]) -> Arc<MemoryStorage> {
    let storage = MemoryStorage::default();
    for (path, content) in files {
        storage.write(path, content.as_bytes(), Timestamp::UNIX_EPOCH);
    }
    Arc::new(storage)
}

struct Places {
    window: TestWindow,
    source: Arc<MemoryStorage>,
    target: Arc<MemoryStorage>,
}

/// In `Harz`, the target lacks two pictures and the source one. `Fest` has
/// another name and place in the target, and `Neu` is not there at all.
fn places(cx: &mut TestAppContext) -> Places {
    let source = [
        ("Harz/a.jpg", "a"),
        ("Harz/b.jpg", "bb"),
        ("Harz/c.jpg", "ccc"),
        ("Harz/d.jpg", "dddd"),
        ("Fest/1.jpg", "one one"),
        ("Fest/2.jpg", "two two two"),
        ("Fest/3.jpg", "three three three"),
        ("Neu/n.jpg", "new picture, long"),
    ];
    let target = [
        ("Harz/a.jpg", "a"),
        ("Harz/b.jpg", "another picture"),
        ("Harz/z.jpg", "a picture of the end"),
        ("Archiv/d.jpg", "dddd"),
        ("Events/Sommerfest/1.jpg", "one one"),
        ("Alt/x.jpg", "an old picture, very old"),
    ];
    open(cx, storage(&source), storage(&target))
}

fn open(cx: &mut TestAppContext, source: Arc<MemoryStorage>, target: Arc<MemoryStorage>) -> Places {
    let window = TestWindow::open(cx);
    show_result(&window, cx, source.clone(), target.clone(), None, rules());
    window.click(cx, "step-folders");
    Places { window, source, target }
}

/// The lines of all pairs, as they are read out.
fn pairs(window: &TestWindow, cx: &mut TestAppContext) -> Vec<String> {
    (0..20usize)
        .filter_map(|i| window.update(cx, |window, _| Some(window.try_find(("folder-pair", i))?.label()?.to_string())))
        .collect()
}

/// The lines of one of the boxes.
fn lines(window: &TestWindow, cx: &mut TestAppContext, side: &str) -> Vec<String> {
    let line = |i| gpui_kit::SharedString::from(format!("folders-line-{side}-{i}"));
    (0..20)
        .filter_map(|i| window.update(cx, |window, _| Some(window.try_find(line(i))?.label()?.to_string())))
        .collect()
}

fn planned(window: &TestWindow, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| {
        let run = window.main.read(cx).run().unwrap().read(cx);
        let plan = run.finished().unwrap().comparison.plan();
        let show = |step: &unikat_core::compare::Transfer| {
            format!("{} -> {} {:?}", step.file().entry.path, step.to(), step.kind())
        };
        plan.transfers().iter().map(show).collect()
    })
}

#[gpui_kit::test]
fn folders_are_paired_and_show_what_is_missing(cx: &mut TestAppContext) {
    let Places { window, .. } = places(cx);
    assert_eq!(
        pairs(&window, cx),
        [
            "Quelle: Fest, 3 Dateien. Kein Gegenstück gefunden",
            "Quelle: Harz, 4 Dateien. Ziel: Harz, 3 Dateien. Quelle hat 1 mehr",
            "Quelle: Neu, 1 Datei. Kein Gegenstück gefunden",
            "Ziel: Alt, 1 Datei. Kein Gegenstück gefunden",
            "Quelle: Harz, 4 Dateien. Ziel: Archiv, 1 Datei. Quelle hat 3 mehr",
            "Quelle: Fest, 3 Dateien. Ziel: Events/Sommerfest, 1 Datei. Quelle hat 2 mehr",
        ]
    );
    assert_eq!(window.label(cx, "folders-all"), "Alle Ordner 6");
    assert_eq!(window.label(cx, "folders-different"), "Unterschiedlich 3");
    window.click(cx, ("folder-pair", 1usize));
    assert!(label(&window, cx, "folders-box-source").starts_with("Quelle: Harz. 4 Dateien, 1 davon auf beiden Seiten"));
    assert_eq!(
        lines(&window, cx, "source"),
        [
            "2 Dateien fehlen im Ziel",
            "b.jpg, 2 B. ",
            "c.jpg, 3 B. ",
            "Eine Datei liegt im Ziel in einem anderen Ordner",
            "d.jpg. Ziel: Archiv/d.jpg",
        ]
    );
    assert_eq!(lines(&window, cx, "target").len(), 3);
    window.assert_accessible(cx, "comparing folders");
    window.click(cx, "folders-alone");
    assert_eq!(pairs(&window, cx).len(), 3);
    assert_eq!(planned(&window, cx), [""; 0], "looking changes nothing");
}

#[gpui_kit::test]
fn missing_files_are_marked_one_by_one_or_all_at_once(cx: &mut TestAppContext) {
    let Places { window, .. } = places(cx);
    window.click(cx, ("folder-pair", 1usize));
    window.click(cx, "folders-copy-source");
    // Another picture has the name of the first one.
    let (b, c) = ("Harz/b.jpg -> Harz/b (2).jpg Copy", "Harz/c.jpg -> Harz/c.jpg Copy");
    assert_eq!(planned(&window, cx), [b, c]);
    assert_eq!(window.label(cx, "folders-copy-source"), "2 Kopien vorgemerkt");
    assert_eq!(lines(&window, cx, "source")[1], "b.jpg, 2 B. wird kopiert");

    // What is left out is not copied, and what is added is.
    click(&window, cx, "folders-file-source-1");
    assert_eq!(planned(&window, cx), [c]);
    click(&window, cx, "folders-file-source-1");
    assert_eq!(planned(&window, cx), [b, c]);
    window.click(cx, "folders-all-source");
    assert_eq!(planned(&window, cx), [""; 0]);
    window.click(cx, "folders-all-source");
    window.click(cx, "folders-move-source");
    assert!(planned(&window, cx).iter().all(|step| step.ends_with("Move")));
    assert_eq!(window.label(cx, "folders-copy-source"), "Kopieren");
    // The other direction has marks of its own.
    window.click(cx, "folders-copy-target");
    assert_eq!(planned(&window, cx).len(), 4);
    window.assert_accessible(cx, "marked files");
    // A second click takes it back.
    window.click(cx, "folders-move-source");
    assert_eq!(planned(&window, cx), ["Harz/b.jpg -> Harz/b (2).jpg Copy", "Harz/z.jpg -> Harz/z.jpg Copy"]);
    let has_decisions =
        |cx: &mut TestAppContext| cx.update(|cx| window.main.read(cx).run().unwrap().read(cx).has_decisions());
    assert!(has_decisions(cx), "a new search asks first");
}

#[gpui_kit::test]
fn a_folder_without_a_counterpart_is_created(cx: &mut TestAppContext) {
    let Places { window, target, .. } = places(cx);
    window.click(cx, ("folder-pair", 2usize));
    window.click(cx, "folders-copy-source");
    window.click(cx, "folders-dry-run");
    assert_eq!(window.page(cx), Page::Search(Step::DryRun));
    window.click(cx, "show-transferred");
    assert_eq!(window.label(cx, 0usize), "n.jpg. Kopieren. Quelle, Neu. Es bleibt: Ziel, Neu . Fehlt im Ziel");
    window.click(cx, "plan-run");
    assert!(asks(&window, cx, "Den Plan ausführen?"));
    window.answer(cx, "Ausführen");
    wait_for_the_end(&window, cx);
    assert!(target.paths().contains(&"Neu/n.jpg".to_owned()));
}

#[gpui_kit::test]
fn a_folder_is_found_by_its_files_and_compared(cx: &mut TestAppContext) {
    let Places { window, .. } = places(cx);
    window.click(cx, ("folder-pair", 0usize));
    click(&window, cx, "folders-find-source");
    let hit = window.label(cx, ("folder-hit", 0usize));
    assert_eq!(hit, "Events/Sommerfest. 1 von 3 Dateien gemeinsam, 33 %");
    window.assert_accessible(cx, "finding a folder");
    window.click(cx, ("folder-hit-choose", 0usize));
    assert_eq!(pairs(&window, cx)[0], "Quelle: Fest, 3 Dateien. Ziel: Events/Sommerfest, 1 Datei. Quelle hat 2 mehr");
    assert_eq!(window.update(cx, |window, _| window.find(("folder-pair", 0usize)).selected()), Some(true));
    window.click(cx, "folders-copy-source");
    assert_eq!(
        planned(&window, cx),
        ["Fest/2.jpg -> Events/Sommerfest/2.jpg Copy", "Fest/3.jpg -> Events/Sommerfest/3.jpg Copy"]
    );

    // From the other side, a folder that is nowhere.
    window.click(cx, "folders-alone");
    window.click(cx, ("folder-pair", 3usize));
    click(&window, cx, "folders-find-target");
    assert!(window.label(cx, "folder-hits-none").starts_with("Dort liegt keine"));
    window.click(cx, "folder-search-cancel");
    assert!(!window.shows(cx, "folder-hits-none"));
}

#[gpui_kit::test]
fn copying_and_moving_ends_with_a_result_for_each_file(cx: &mut TestAppContext) {
    let Places { window, source, target } = places(cx);
    window.click(cx, ("folder-pair", 1usize));
    window.click(cx, "folders-move-source");
    window.click(cx, "folders-copy-target");
    window.click(cx, "folders-dry-run");
    assert_eq!(window.label(cx, "plan-move"), "2 verschieben. 5 B");
    assert_eq!(window.label(cx, "plan-copy"), "2 kopieren. 35 B");
    window.click(cx, "show-transferred");
    let row = window.label(cx, 0usize);
    assert!(row.starts_with("b.jpg. Verschieben. Quelle, Harz") && row.ends_with("Neuer Name: b (2).jpg"), "{row}");
    window.assert_accessible(cx, "a dry run with transfers");
    window.click(cx, "plan-run");
    let text = question(&window, cx);
    assert!(text.contains("Archiv“ werden 2 Dateien verschoben (5 B)"), "{text}");
    assert!(text.contains("Handy“ bekommt 2 Kopien (35 B)"), "{text}");
    // Three duplicates go, and the originals of what is moved.
    assert!(text.contains("Dateien (17 B) kommen in den Papierkorb"), "{text}");
    source.write("Harz/c.jpg", b"edited", Timestamp::UNIX_EPOCH);
    window.answer(cx, "Ausführen");
    wait_for_the_end(&window, cx);

    assert!(target.paths().contains(&"Harz/b (2).jpg".to_owned()) && source.paths().contains(&"Harz/z.jpg".to_owned()));
    assert!(!source.paths().contains(&"Harz/b.jpg".to_owned()));
    assert_eq!(window.label(cx, "log-result"), "Erledigt, bis auf eine Datei");
    let row = window.label(cx, 0usize);
    assert!(row.starts_with("c.jpg. Nicht verschoben") && row.ends_with("Seit der Suche geändert"), "{row}");
    window.click(cx, "log-show-all");
    let row = window.label(cx, 3usize);
    assert!(row.starts_with("b.jpg. Verschoben. Quelle, Harz. Es bleibt: Ziel, Harz"), "{row}");
    assert!(row.contains("Original liegt im Papierkorb") && row.contains("b (2).jpg"), "{row}");
    assert_eq!(window.label(cx, "log-moved-total"), "1 verschoben. 2 B");
    window.assert_accessible(cx, "a run with transfers");
    let [logged] = &logs(&window)[..] else { panic!("one run has one log") };
    assert!(logged.states.iter().any(|state| matches!(state, State::Done(Outcome::Moved { .. }))));
    window.click(cx, "nav-logs");
    wait_until(cx, |cx| window.shows(cx, gpui_kit::SharedString::from("log-0")));
    assert!(label(&window, cx, "log-0").ends_with("3 gelöscht, 2 kopiert, 1 verschoben, 1 nicht erledigt"));

    // The result is of the past now.
    window.click(cx, "nav-search");
    window.click(cx, "step-folders");
    assert!(window.shows(cx, "folders-locked") && !window.shows(cx, "folders-copy-source"));
    window.assert_accessible(cx, "folders after the run");
}

/// The original of a move needs the consent of the user where there is no
/// trash, like every other file.
#[gpui_kit::test]
fn moving_from_a_place_without_a_trash_asks_for_consent(cx: &mut TestAppContext) {
    let source = MemoryStorage::without_trash();
    source.write("Neu/n.jpg", b"new", Timestamp::UNIX_EPOCH);
    let Places { window, source, target } = open(cx, Arc::new(source), storage(&[("Alt/x.jpg", "old picture")]));
    window.click(cx, "folders-move-source");
    window.click(cx, "folders-dry-run");
    assert!(window.label(cx, 0usize).ends_with("Das Original wird endgültig gelöscht"));
    window.click(cx, "plan-run");
    assert!(question(&window, cx).contains("Eine Datei (3 B) wäre sofort weg"));
    window.answer(cx, "Ausführen und eine Datei endgültig löschen");
    wait_for_the_end(&window, cx);
    assert_eq!((source.paths().len(), target.paths()), (0, vec!["Alt/x.jpg".into(), "Neu/n.jpg".into()]));
}

#[gpui_kit::test]
fn what_is_not_certain_cannot_be_transferred(cx: &mut TestAppContext) {
    let target = storage(&[("Harz/a.jpg", "a")]);
    target.add_unchecked(Unchecked { path: "Harz/b.jpg".into(), reason: Reason::Placeholder });
    let Places { window, .. } = open(cx, storage(&[("Harz/a.jpg", "a"), ("Harz/b.jpg", "bb")]), target);
    assert_eq!(pairs(&window, cx), ["Quelle: Harz, 2 Dateien. Ziel: Harz, 1 Datei. Quelle hat 1 mehr"]);
    let lines = lines(&window, cx, "source");
    assert!(lines[0].starts_with("Eine Datei ist im Ziel vielleicht unter dem"), "{lines:?}");
    assert!(!window.shows(cx, "folders-copy-source"));

    // The list ended early.
    let target = storage(&[("Harz/a.jpg", "a")]);
    target.interrupt();
    let Places { window, .. } = open(cx, storage(&[("Harz/a.jpg", "a"), ("Harz/b.jpg", "bb")]), target);
    assert!(label(&window, cx, "folders-incomplete-0").contains("Archiv wurde nicht vollständig durchsucht"));
    assert!(!window.shows(cx, "folders-copy-source"));
}

/// A search in one folder has nothing to compare.
#[gpui_kit::test]
fn one_place_says_that_it_takes_two(cx: &mut TestAppContext) {
    use unikat_core::compare;
    use unikat_core::place::{Place, Scope};
    use unikat_desktop::main_window::Search;
    use unikat_desktop::search_run::{Finished, SearchRun};
    let window = TestWindow::open(cx);
    let (scope, rules) = (Scope::One(Place::Local { folder: window.dir.path().into() }), RuleSet::new("Fotos"));
    let files = storage(&[("a.jpg", "a")]);
    let finished = tokio::runtime::Runtime::new().unwrap().block_on(async {
        let search =
            compare::Search::new(&scope, rules.clone(), &[], |_| std::future::ready(Ok(files.clone() as Arc<_>)));
        let search = Arc::new(search.await.unwrap());
        let comparison = search.run(&|_| {}).await;
        Finished { search, comparison }
    });
    window.update(cx, |window_, cx| {
        let run = cx.new(|_| SearchRun::over(Search { scope, rules }, finished));
        window.main.update(cx, |main, cx| main.open_search(run, window_, cx));
    });
    window.click(cx, "step-folders");
    assert!(window.label(cx, "empty").contains("Dafür braucht es zwei Orte"));
}

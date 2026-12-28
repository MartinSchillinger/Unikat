//! The dry run, deleting, and the logs. Whatever is really deleted here is in
//! the memory, so that nothing gets into the trash of this computer.

use std::path::{Path, PathBuf};

use futures_util::future::BoxFuture;
use jiff::Timestamp;
use tokio::sync::Semaphore;
use unikat_core::compare;
use unikat_core::place::{AccountId, Place, Scope};
use unikat_core::rules::{DeleteIn, RuleSet};
use unikat_core::run::{Outcome, Run, State, Way, Why, log};
use unikat_core::storage::memory::MemoryStorage;
use unikat_core::storage::{Checksum, ChecksumKind, Content, FileEntry, FileIdentity, Found, NewFile, Storage};
use unikat_core::{Error, Result};
use unikat_desktop::deletion;
use unikat_desktop::main_window::Search;
use unikat_desktop::main_window::updates::Activity;
use unikat_desktop::search_run::{Finished, SearchRun};
use unikat_desktop::update::{self, InstallKind};

use super::duplicates::{click, found, label, set_up, write};
use super::*;

/// Files in the memory that go to the trash one by one, when the test lets
/// them.
struct Files {
    memory: MemoryStorage,
    /// What does not fit in the trash.
    refused: &'static [&'static str],
    turns: Semaphore,
}

impl Files {
    fn new(memory: MemoryStorage, refused: &'static [&'static str], turns: usize) -> Arc<Self> {
        for name in ["a.jpg", "b.jpg", "c.jpg"] {
            memory.write(&format!("Bilder/{name}"), name.as_bytes(), Timestamp::UNIX_EPOCH);
        }
        Arc::new(Self { memory, refused, turns: Semaphore::new(turns) })
    }
}

/// As many files as there are, and more.
const ALL: usize = 100;

impl Storage for Files {
    fn has_trash(&self) -> bool {
        self.memory.has_trash()
    }
    fn list<'a>(&'a self, report: &'a (dyn Fn(Found) + Send + Sync)) -> BoxFuture<'a, Result<()>> {
        self.memory.list(report)
    }
    fn checksum<'a>(&'a self, file: &'a FileEntry, kind: ChecksumKind) -> BoxFuture<'a, Result<Checksum>> {
        self.memory.checksum(file, kind)
    }
    fn identity<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<FileIdentity>> {
        self.memory.identity(file)
    }
    fn verify<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.memory.verify(file)
    }
    fn trash<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.turns.acquire().await.unwrap().forget();
            if self.refused.contains(&file.path.as_str()) {
                return Err(Error::NoTrash(file.path.clone()));
            }
            self.memory.trash(file).await
        })
    }
    fn delete_forever<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.memory.delete_forever(file)
    }
    fn content<'a>(&'a self, file: &'a FileEntry, folder: &'a Path) -> BoxFuture<'a, Result<Content>> {
        self.memory.content(file, folder)
    }
    fn create<'a>(&'a self, new: &'a NewFile, content: &'a Content) -> BoxFuture<'a, Result<FileEntry>> {
        self.memory.create(new, content)
    }
    fn shared(&self, file: &FileEntry) -> bool {
        file.path.ends_with("c.jpg")
    }
}

pub(super) fn rules() -> RuleSet {
    RuleSet { delete_in: DeleteIn::Source, ..RuleSet::new("Fotos") }
}

/// Shows the result of a search in which the files of `source` are all in the
/// target, too, and are to go from the source.
fn show_found(window: &TestWindow, cx: &mut TestAppContext, source: &Arc<Files>) {
    show_found_by(window, cx, source, None, rules());
}

fn show_found_by(
    window: &TestWindow,
    cx: &mut TestAppContext,
    source: &Arc<Files>,
    online: Option<Place>,
    rules: RuleSet,
) {
    let target = Files::new(MemoryStorage::default(), &[], ALL);
    show_result(window, cx, source.clone(), target, online, rules);
    window.click(cx, "step-dry-run");
}

/// Shows what a search finds in these two places. Without `online`, they count
/// as the folders `Handy` and `Archiv`.
pub(super) fn show_result(
    window: &TestWindow,
    cx: &mut TestAppContext,
    source: Arc<dyn Storage>,
    target: Arc<dyn Storage>,
    online: Option<Place>,
    rules: RuleSet,
) {
    let [here, there] = ["Handy", "Archiv"].map(|name| {
        let folder = window.dir.path().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Place::Local { folder }
    });
    let scope = Scope::Two { source: online.unwrap_or(here), target: there };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let finished = runtime.block_on(async {
        let search = compare::Search::new(&scope, rules.clone(), &[], |place| {
            let is_target = matches!(&place, Place::Local { folder } if folder.ends_with("Archiv"));
            std::future::ready(Ok(if is_target { target.clone() } else { source.clone() }))
        });
        let search = Arc::new(search.await.unwrap());
        let comparison = search.run(&|_| {}).await;
        Finished { search, comparison }
    });
    window.update(cx, |window_, cx| {
        let run = cx.new(|_| SearchRun::over(Search { scope, rules }, finished));
        window.main.update(cx, |main, cx| main.open_search(run, window_, cx));
    });
}

fn is_busy(window: &TestWindow, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| window.main.read(cx).deletion().read(cx).is_busy())
}

pub(super) fn wait_for_the_end(window: &TestWindow, cx: &mut TestAppContext) {
    wait_until(cx, |cx| !is_busy(window, cx));
}

/// What the question that is open says.
pub(super) fn question(window: &TestWindow, cx: &mut TestAppContext) -> String {
    window.label(cx, "question")
}

pub(super) fn asks(window: &TestWindow, cx: &mut TestAppContext, title: &str) -> bool {
    window.update(cx, |window, _| window.within("dialog").try_find_by_label(title).is_some())
}

fn shows(window: &TestWindow, cx: &mut TestAppContext, id: &str) -> bool {
    window.shows(cx, gpui_kit::SharedString::from(id.to_owned()))
}

fn show_dry_run(window: &TestWindow, cx: &mut TestAppContext) {
    cx.update(|cx| window.main.update(cx, |main, cx| main.show(Page::Search(Step::DryRun), cx)));
}

pub(super) fn logs(window: &TestWindow) -> Vec<log::Logged> {
    let list = log::list(&window.dir.path().join(log::FOLDER)).unwrap();
    assert!(list.unreadable.is_empty());
    list.entries.iter().map(|entry| log::read(&entry.path).unwrap()).collect()
}

#[gpui_kit::test]
fn a_dry_run_lists_what_would_happen_and_changes_nothing(cx: &mut TestAppContext) {
    let window = found(cx);
    let before = tree(window.dir.path().join("Handy"));
    window.click(cx, "found-dry-run");
    assert_eq!(window.page(cx), Page::Search(Step::DryRun));
    assert!(window.label(cx, "dry-run-banner").starts_with("Das ist ein Probelauf."));
    assert_eq!(window.label(cx, "show-all"), "Alles 3");
    assert_eq!(window.label(cx, "show-deleted"), "Löschen 2");
    assert_eq!(window.label(cx, "plan-untouched"), "1 nicht angefasst. 1 noch zu entscheiden");
    let row = window.label(cx, 0usize);
    assert!(row.starts_with("berg.jpg. ") && row.contains("Quelle, 2024. Es bleibt: Ziel, Kopien"), "{row}");
    assert!(row.ends_with("Regel"), "{row}");
    window.assert_accessible(cx, "the dry run");
    window.click(cx, "show-untouched");
    assert!(window.label(cx, 0usize).ends_with("Es bleibt: alle 2 Kopien. Noch zu entscheiden"));

    // A decision changes the plan.
    window.click(cx, "step-duplicates");
    click(&window, cx, "copy-0-0");
    window.click(cx, "step-dry-run");
    assert_eq!(window.label(cx, "show-deleted"), "Löschen 3");

    window.click(cx, "plan-run");
    window.answer(cx, "Abbrechen");
    assert!(!is_busy(&window, cx) && window.shows(cx, "plan-run"));
    assert_eq!(tree(window.dir.path().join("Handy")), before);
    assert_eq!(logs(&window), []);
}

/// Every file below a folder, with its content.
fn tree(folder: PathBuf) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(tree(path));
        } else {
            let content = std::fs::read_to_string(&path).unwrap();
            files.push((path, content));
        }
    }
    files.sort();
    files
}

/// The rules can leave the dry run out. The question still comes.
#[gpui_kit::test]
fn without_a_dry_run_the_question_comes_at_once(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let source = Files::new(MemoryStorage::default(), &[], ALL);
    show_found_by(&window, cx, &source, None, RuleSet { dry_run: false, ..rules() });
    window.click(cx, "step-duplicates");
    window.click(cx, "found-dry-run");
    assert!(question(&window, cx).contains("3 Dateien (15 B)"));
    window.answer(cx, "Abbrechen");
    assert_eq!((source.memory.paths().len(), logs(&window)), (3, vec![]));
}

#[gpui_kit::test]
fn files_go_to_the_trash_after_a_question_that_names_them(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let source = Files::new(MemoryStorage::default(), &[], ALL);
    show_found(&window, cx, &source);
    window.click(cx, "plan-run");
    assert!(asks(&window, cx, "3 Dateien in den Papierkorb legen?"));
    let question = question(&window, cx);
    assert!(question.contains("Handy“: 3 Dateien (15 B)"), "{question}");
    assert!(question.contains("Eine Datei gehört anderen"), "{question}");
    assert!(question.contains("Papierkorb dieses Rechners"), "{question}");
    // It changed after the search.
    source.memory.write("Bilder/b.jpg", b"edited", Timestamp::UNIX_EPOCH);
    window.answer(cx, "In den Papierkorb legen");
    wait_for_the_end(&window, cx);

    assert_eq!(source.memory.trashed(), ["Bilder/a.jpg", "Bilder/c.jpg"]);
    assert_eq!(source.memory.paths(), ["Bilder/b.jpg"]);
    assert_eq!(window.label(cx, "log-result"), "Erledigt, bis auf eine Datei");
    assert_eq!(window.label(cx, "log-trashed-total"), "2 im Papierkorb. 10 B");
    // The one that stays is what the user has to know.
    assert!(window.is_chosen(cx, "log-show-left"));
    let row = window.label(cx, 0usize);
    assert!(row.starts_with("b.jpg. Nicht gelöscht"), "{row}");
    window.assert_accessible(cx, "a run that ended");
    window.click(cx, "log-show-all");
    assert!(window.label(cx, 0usize).starts_with("a.jpg. Im Papierkorb"));

    // The same is in the logs.
    let [logged] = &logs(&window)[..] else { panic!("one run has one log") };
    let left = State::Done(Outcome::Left(Why::Changed));
    let trashed = State::Done(Outcome::Deleted(Way::Trash));
    assert_eq!(logged.states, [trashed.clone(), left, trashed]);
    window.click(cx, "nav-logs");
    wait_until(cx, |cx| shows(&window, cx, "log-0"));
    let entry = label(&window, cx, "log-0");
    assert!(entry.ends_with("2 gelöscht, 1 nicht erledigt"), "{entry}");
    window.assert_accessible(cx, "the list of logs");
    click(&window, cx, "log-0");
    wait_until(cx, |cx| window.shows(cx, "log-result"));
    assert_eq!(window.label(cx, "log-result"), "Erledigt, bis auf eine Datei");
    assert!(!window.shows(cx, "log-go-on"));
    window.assert_accessible(cx, "a log");
    window.click(cx, "log-back");
    assert!(shows(&window, cx, "log-0"));

    // The plan is used up, and its result cannot be changed any more.
    assert!(cx.update(|cx| window.main.read(cx).run().unwrap().read(cx).is_locked()));
    show_dry_run(&window, cx);
    assert!(!window.shows(cx, "run-back") && !window.shows(cx, "plan-run"));
    window.click(cx, "run-new-search");
    assert_eq!(window.page(cx), Page::Search(Step::Setup));
}

/// How long there is a way back differs between accounts.
#[gpui_kit::test]
fn the_question_says_how_long_onedrive_keeps_the_files(cx: &mut TestAppContext) {
    let settings = ONE_ACCOUNT;
    for (settings, days) in [
        (settings.to_owned(), "30 Tage lang im Browser"),
        (
            settings.replace("personal", "business"),
            "93 Tage lang im Browser, im Papierkorb von OneDrive, wenn euer Admin",
        ),
    ] {
        let window = TestWindow::open_with(&settings, cx);
        let source = Files::new(MemoryStorage::default(), &[], ALL);
        let place = Place::OneDrive { account: AccountId(DRIVE.into()), folder: "Bilder".into() };
        show_found_by(&window, cx, &source, Some(place), rules());
        window.click(cx, "plan-run");
        let text = question(&window, cx);
        assert!(text.contains("OneDrive") && text.contains(days), "{text}");
    }
}

#[gpui_kit::test]
fn without_a_trash_files_only_go_after_the_user_agreed(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let source = Files::new(MemoryStorage::without_trash(), &[], ALL);
    show_found(&window, cx, &source);
    assert!(window.label(cx, "plan-forever").starts_with("3 endgültig löschen"));
    assert!(window.label(cx, 0usize).starts_with("a.jpg. Endgültig löschen"));
    window.click(cx, "plan-run");
    let text = question(&window, cx);
    assert!(asks(&window, cx, "Hier gibt es keinen Papierkorb"));
    assert!(text.contains("Handy“") && text.contains("3 Dateien (15 B) wären sofort weg"), "{text}");
    window.press(cx, "enter");
    assert!(!is_busy(&window, cx) && !window.shows(cx, "question"), "enter does not agree");
    assert_eq!((source.memory.paths().len(), logs(&window)), (3, vec![]));

    window.click(cx, "plan-run");
    window.answer(cx, "3 Dateien endgültig löschen");
    wait_for_the_end(&window, cx);
    assert_eq!(source.memory.paths(), [""; 0]);
    assert_eq!(window.label(cx, "log-result"), "Erledigt");
    assert_eq!(window.label(cx, "log-deleted-total"), "3 endgültig gelöscht. 15 B");
}

#[gpui_kit::test]
fn a_file_that_does_not_fit_in_the_trash_needs_its_own_consent(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let source = Files::new(MemoryStorage::default(), &["Bilder/b.jpg"], ALL);
    show_found(&window, cx, &source);
    window.click(cx, "plan-run");
    window.answer(cx, "In den Papierkorb legen");
    wait_for_the_end(&window, cx);
    let text = question(&window, cx);
    assert!(text.contains("Eine Datei (5 B) hat der Papierkorb nicht angenommen"), "{text}");
    window.answer(cx, "Abbrechen");
    assert_eq!(source.memory.paths(), ["Bilder/b.jpg"]);
    assert!(window.label(cx, 0usize).starts_with("b.jpg. Nicht gelöscht"));

    // It can still be decided later.
    window.click(cx, "run-forever");
    window.answer(cx, "Eine Datei endgültig löschen");
    wait_for_the_end(&window, cx);
    assert_eq!(source.memory.paths(), [""; 0]);
    assert_eq!(window.label(cx, "log-result"), "Erledigt");
}

#[gpui_kit::test]
fn a_run_can_be_stopped_and_nothing_else_starts_meanwhile(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let source = Files::new(MemoryStorage::default(), &[], 1);
    show_found(&window, cx, &source);
    window.click(cx, "plan-run");
    window.answer(cx, "In den Papierkorb legen");
    // The second file waits for its turn.
    wait_until(cx, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        window.shows(cx, "run-status") && window.label(cx, "run-status") == "1 von 3 Dateien"
    });
    window.assert_accessible(cx, "a run that works");

    // No other search.
    let toasts = window.toasts(cx);
    window.click(cx, "step-duplicates");
    window.click(cx, "step-setup");
    set_up(&window, cx);
    window.click(cx, "delete-source");
    window.click(cx, "search-start");
    assert_eq!(window.toasts(cx), toasts + 1);
    assert!(cx.update(|cx| window.main.read(cx).run().unwrap().read(cx).finished().is_some()));
    // The log is not one of those that were interrupted.
    window.click(cx, "nav-logs");
    assert!(!shows(&window, cx, "log-0"));

    show_dry_run(&window, cx);
    window.click(cx, "run-stop");
    assert!(is_busy(&window, cx), "the file it is at comes to its end");
    source.turns.add_permits(1);
    wait_for_the_end(&window, cx);
    assert_eq!(source.memory.paths(), ["Bilder/c.jpg"]);
    assert_eq!(window.label(cx, "log-result"), "Angehalten, eine Datei ist noch offen");
    window.assert_accessible(cx, "a run that was stopped");

    source.turns.add_permits(ALL);
    window.click(cx, "run-go-on");
    wait_for_the_end(&window, cx);
    assert_eq!(source.memory.paths(), [""; 0]);
    assert_eq!((window.label(cx, "log-result").as_str(), logs(&window).len()), ("Erledigt", 1));
}

/// An update ends Unikat, so it waits. The other way round, nothing is
/// deleted while one is installed.
#[gpui_kit::test]
fn updates_and_deleting_wait_for_each_other(cx: &mut TestAppContext) {
    let (_runtime, channel) = updates::release_channel("0.5.0", updates::common::PACKAGE);
    cx.update(|cx| cx.set_global(channel));
    let window = TestWindow::open(cx);
    cx.update(|cx| {
        window.main.read(cx).updates().clone().update(cx, |updates, _| updates.kind = InstallKind::SelfUpdate)
    });
    cx.executor().advance_clock(update::FIRST_CHECK_DELAY);
    let source = Files::new(MemoryStorage::default(), &[], 0);
    show_found(&window, cx, &source);

    let hold = |cx: &mut TestAppContext, held| {
        cx.update(|cx| window.main.read(cx).deletion().clone().update(cx, |deletion, _| deletion.set_held(held)))
    };
    hold(cx, true);
    window.click(cx, "plan-run");
    assert_eq!((window.toasts(cx), window.shows(cx, "question")), (1, false));
    hold(cx, false);

    window.click(cx, "plan-run");
    window.answer(cx, "In den Papierkorb legen");
    assert!(is_busy(&window, cx));
    assert_eq!(window.label(cx, "update-bar"), "Das Update wartet, bis Unikat mit deinen Dateien fertig ist.");
    window.click(cx, "update-install");
    assert_eq!(window.activity(cx), Activity::Idle);
    source.turns.add_permits(ALL);
    wait_for_the_end(&window, cx);
    assert_eq!(window.label(cx, "update-bar"), "Unikat 0.5.0 ist verfügbar.");
}

#[gpui_kit::test]
fn closing_the_window_lets_the_run_end_first(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let source = Files::new(MemoryStorage::default(), &[], 0);
    show_found(&window, cx, &source);
    window.click(cx, "plan-run");
    window.answer(cx, "In den Papierkorb legen");
    wait_until(cx, |cx| window.shows(cx, "run-status") && window.label(cx, "run-status") == "0 von 3 Dateien");
    window.press(cx, primary("cmd-w", "ctrl-w"));
    window.answer(cx, "Abbrechen");
    assert!(is_busy(&window, cx) && cx.windows().len() == 1);

    window.press(cx, primary("cmd-w", "ctrl-w"));
    window.answer(cx, "Anhalten und beenden");
    assert_eq!(cx.windows().len(), 1, "the file it is at comes to its end");
    source.turns.add_permits(1);
    wait_until(cx, |cx| cx.windows().is_empty());
    assert_eq!(source.memory.trashed(), ["Bilder/a.jpg"]);
    let [logged] = &logs(&window)[..] else { panic!("one run has one log") };
    assert!(logged.ended.is_some());
    assert_eq!(logged.summary().open.files, 2);
}

/// After a crash, the user hears about it, and the rest can be done. These
/// files are real, so they change before that: then nothing may be deleted.
#[gpui_kit::test]
fn an_interrupted_run_is_reported_and_goes_on_from_its_log(cx: &mut TestAppContext) {
    let window = found(cx);
    let run = window.main.read_with(cx, |main, _| main.run().unwrap().clone());
    let prepare = run.read_with(cx, |run, _| {
        let (setup, finished) = (run.setup().clone(), run.finished().unwrap());
        let (search, plan) = (finished.search.clone(), finished.comparison.plan());
        let folder = window.dir.path().join(log::FOLDER);
        async move { Run::new(&search, setup.scope, setup.rules, &plan, folder).await }
    });
    // It never got to work.
    drop(tokio::runtime::Runtime::new().unwrap().block_on(prepare).unwrap());
    cx.update(deletion::report_interrupted);
    wait_until(cx, |cx| window.toasts(cx) == 1);

    write(&window, &[("Handy/2024/berg.jpg", "another mountain"), ("Handy/2024/strand.jpg", "another beach")]);
    window.click(cx, "nav-logs");
    wait_until(cx, |cx| shows(&window, cx, "log-0"));
    assert!(label(&window, cx, "log-0").ends_with("unterbrochen"));
    click(&window, cx, "log-0");
    wait_until(cx, |cx| window.shows(cx, "log-go-on"));
    assert_eq!(window.label(cx, "log-result"), "Unterbrochen");
    window.assert_accessible(cx, "the log of an interrupted run");
    window.click(cx, "log-go-on");
    assert_eq!(window.page(cx), Page::Search(Step::DryRun));
    wait_for_the_end(&window, cx);
    assert_eq!(window.label(cx, "log-result"), "Erledigt, bis auf 2 Dateien");
    let [logged] = &logs(&window)[..] else { panic!("it goes on in the same log") };
    assert_eq!(logged.states, [State::Done(Outcome::Left(Why::Changed)), State::Done(Outcome::Left(Why::Changed))]);
    assert_eq!(tree(window.dir.path().join("Handy")).len(), 4);
    // The plan of the search on screen is another matter.
    window.click(cx, "run-back");
    assert!(window.shows(cx, "plan-run"));
}

/// Without a log nothing is deleted, and the user hears why.
#[gpui_kit::test]
fn nothing_is_deleted_if_the_log_cannot_be_written(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let source = Files::new(MemoryStorage::default(), &[], ALL);
    show_found(&window, cx, &source);
    // A file is in the way of the folder.
    std::fs::write(window.dir.path().join(log::FOLDER), "").unwrap();
    window.click(cx, "plan-run");
    window.answer(cx, "In den Papierkorb legen");
    wait_for_the_end(&window, cx);
    assert!(window.label(cx, "run-problem").contains("Ohne Protokoll ändert Unikat nichts."));
    assert_eq!(source.memory.paths().len(), 3);
    window.assert_accessible(cx, "a run that did not start");
    window.click(cx, "run-back");
    assert!(window.shows(cx, "plan-run"));
}

/// Opening the places can take long, for example with a drive that is gone.
#[gpui_kit::test]
fn a_run_that_is_still_prepared_ends_at_once(cx: &mut TestAppContext) {
    let window = TestWindow::open(cx);
    let deletion = cx.update(|cx| window.main.read(cx).deletion().clone());
    cx.update(|cx| deletion.update(cx, |deletion, cx| deletion.resume(std::future::pending(), cx)));
    show_dry_run(&window, cx);
    assert!(is_busy(&window, cx));
    assert_eq!(window.label(cx, "run-status"), "Unikat bereitet alles vor …");
    window.press(cx, primary("cmd-w", "ctrl-w"));
    window.answer(cx, "Anhalten und beenden");
    assert!(cx.windows().is_empty());
}

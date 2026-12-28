use std::future::ready;

use super::*;
use crate::compare::{By, Comparison};
use crate::place::AccountId;
use crate::rules::DeleteIn;
use crate::storage::local::LocalStorage;
use crate::storage::memory::MemoryStorage;
use crate::storage::{Checksum, ChecksumKind, Content, FileEntry, FileIdentity, Found, NewFile};
use futures_util::future::BoxFuture;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

/// Two places in memory, both with the same pictures, of which those in the
/// source are to go. They count as two OneDrive accounts.
struct Places {
    source: Arc<MemoryStorage>,
    target: Arc<MemoryStorage>,
    /// For the logs.
    folder: tempfile::TempDir,
}

fn online(account: &str) -> Place {
    Place::OneDrive { account: AccountId(account.into()), folder: String::new() }
}

fn scope() -> Scope {
    Scope::Two { source: online("a"), target: online("b") }
}

fn rules() -> RuleSet {
    RuleSet { delete_in: DeleteIn::Source, ..RuleSet::new("Fotos") }
}

fn write(storage: &MemoryStorage, path: &str, content: &str) {
    storage.write(path, content.as_bytes(), Timestamp::UNIX_EPOCH);
}

fn places(source: MemoryStorage, names: &[&str]) -> Places {
    let places = Places { source: source.into(), target: Arc::default(), folder: tempfile::tempdir().unwrap() };
    for name in names {
        write(&places.source, name, name);
        write(&places.target, name, name);
    }
    places
}

impl Places {
    /// Searches, and prepares to delete what was found. `source` stands in
    /// for the source.
    async fn run_with(&self, source: Arc<dyn Storage>) -> Run {
        let scope = scope();
        let search = Search::new(&scope, rules(), &[], |place| {
            let storage: Arc<dyn Storage> = if place == online("a") { source.clone() } else { self.target.clone() };
            ready(Ok(storage))
        });
        let search = search.await.unwrap();
        let plan = search.run(&|_| {}).await.plan();
        Run::new(&search, scope, rules(), &plan, self.logs()).await.unwrap()
    }

    async fn run(&self) -> Run {
        self.run_with(self.source.clone()).await
    }

    async fn resume(&self, path: &Path) -> Result<Run> {
        Run::resume(path.to_owned(), &[], |place| {
            let storage: Arc<dyn Storage> =
                if place == online("a") { self.source.clone() } else { self.target.clone() };
            ready(Ok(storage))
        })
        .await
    }

    fn logs(&self) -> PathBuf {
        self.folder.path().join("not there yet")
    }
}

fn outcomes(run: &Run) -> Vec<State> {
    run.states()
}

fn done(way: Way) -> State {
    State::Done(Outcome::Deleted(way))
}

fn left(why: Why) -> State {
    State::Done(Outcome::Left(why))
}

/// What the log says, which always has to be what the run knows.
fn logged(run: &Run) -> log::Logged {
    let logged = log::read(run.path()).unwrap();
    assert_eq!((&logged.steps[..], logged.states.clone()), (run.steps(), run.states()));
    logged
}

async fn work(run: &Run) {
    run.work(HashSet::new(), &|_| {}).await.unwrap();
}

/// A storage that does something right before a file goes to the trash.
struct Meddling<F> {
    storage: Arc<MemoryStorage>,
    before_trash: F,
}

impl<F: Fn(&FileEntry) -> BoxFuture<'static, Result<()>> + Send + Sync> Storage for Meddling<F> {
    fn has_trash(&self) -> bool {
        self.storage.has_trash()
    }
    fn list<'a>(&'a self, report: &'a (dyn Fn(Found) + Send + Sync)) -> BoxFuture<'a, Result<()>> {
        self.storage.list(report)
    }
    fn checksum<'a>(&'a self, file: &'a FileEntry, kind: ChecksumKind) -> BoxFuture<'a, Result<Checksum>> {
        self.storage.checksum(file, kind)
    }
    fn identity<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<FileIdentity>> {
        self.storage.identity(file)
    }
    fn verify<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.storage.verify(file)
    }
    fn trash<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            (self.before_trash)(file).await?;
            self.storage.trash(file).await
        })
    }
    fn delete_forever<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.storage.delete_forever(file)
    }
    fn content<'a>(&'a self, file: &'a FileEntry, folder: &'a Path) -> BoxFuture<'a, Result<Content>> {
        self.storage.content(file, folder)
    }
    fn create<'a>(&'a self, new: &'a NewFile, content: &'a Content) -> BoxFuture<'a, Result<FileEntry>> {
        self.storage.create(new, content)
    }
}

fn meddling<F>(places: &Places, before_trash: F) -> Arc<dyn Storage>
where
    F: Fn(&FileEntry) -> BoxFuture<'static, Result<()>> + Send + Sync + 'static,
{
    Arc::new(Meddling { storage: places.source.clone(), before_trash })
}

#[tokio::test]
async fn deletes_to_the_trash_and_keeps_a_log() {
    let places = places(MemoryStorage::default(), &["a.jpg", "b.jpg"]);
    let run = places.run().await;
    assert_eq!(places.source.paths().len(), 2, "preparing changes nothing");
    assert_eq!(logged(&run).ended, None);
    work(&run).await;
    assert_eq!((places.source.paths().len(), places.target.paths().len()), (0, 2));
    let mut trashed = places.source.trashed();
    trashed.sort();
    assert_eq!(trashed, ["a.jpg", "b.jpg"]);
    assert_eq!(outcomes(&run), [done(Way::Trash), done(Way::Trash)]);
    assert_eq!(run.summary().trashed, Total { files: 2, bytes: 10 });

    let logged = logged(&run);
    assert!(logged.ended.is_some() && logged.error.is_none());
    assert_eq!((&logged.head.scope, &logged.head.rules), (&scope(), &rules()));
    let logs = log::list(&places.logs()).unwrap();
    assert_eq!(logs.unreadable, []);
    assert_eq!(logs.entries[0].rest.unwrap().1, run.summary());
}

#[tokio::test]
async fn what_changed_or_went_since_the_search_is_left_alone() {
    let places = places(MemoryStorage::default(), &["changed", "gone", "copy changed", "copy gone", "fine"]);
    let run = places.run().await;
    write(&places.source, "changed", "CHANGED");
    places.source.remove("gone");
    write(&places.target, "copy changed", "COPY CHANGED");
    places.target.remove("copy gone");
    work(&run).await;
    let what = |name: &str| {
        let i = run.steps().iter().position(|step| step.file().entry.path == name).unwrap();
        outcomes(&run)[i].clone()
    };
    assert_eq!(what("changed"), left(Why::Changed));
    assert_eq!(what("gone"), left(Why::Gone));
    assert_eq!(what("copy changed"), left(Why::NoCopy));
    assert_eq!(what("copy gone"), left(Why::NoCopy));
    assert_eq!(what("fine"), done(Way::Trash));
    assert_eq!(places.source.paths(), ["changed", "copy changed", "copy gone"]);
    logged(&run);
}

#[tokio::test]
async fn one_copy_that_is_still_there_is_enough() {
    let places = places(MemoryStorage::default(), &["a"]);
    write(&places.target, "b", "a");
    write(&places.target, "c", "a");
    let run = places.run().await;
    places.target.remove("a");
    write(&places.target, "b", "B");
    work(&run).await;
    assert_eq!(outcomes(&run), [done(Way::Trash)]);
}

#[tokio::test]
async fn a_file_that_became_its_own_copy_stays() {
    let places = places(MemoryStorage::default(), &["a"]);
    let run = places.run().await;
    // Somebody put a link in the place of the copy.
    places.source.identify("a", "one");
    places.target.identify("a", "one");
    work(&run).await;
    assert_eq!(outcomes(&run), [left(Why::SameFile)]);
    assert_eq!(places.source.paths(), ["a"]);
}

#[tokio::test]
async fn without_a_trash_only_the_files_go_that_the_user_agreed_to() {
    let places = places(MemoryStorage::without_trash(), &["a", "b", "c"]);
    let run = places.run().await;
    assert!(!run.has_trash(Side::Source) && run.has_trash(Side::Target));
    work(&run).await;
    assert_eq!(outcomes(&run), [left(Why::NoTrash), left(Why::NoTrash), left(Why::NoTrash)]);
    assert_eq!(places.source.paths(), ["a", "b", "c"], "nothing goes without asking");

    write(&places.target, "c", "C");
    run.work([0, 2].into(), &|_| {}).await.unwrap();
    assert_eq!(outcomes(&run), [done(Way::Forever), left(Why::NoTrash), left(Why::NoCopy)]);
    assert_eq!(places.source.paths(), ["b", "c"]);
    assert_eq!(run.summary().forever, Total { files: 1, bytes: 1 });
    logged(&run);
    let text = std::fs::read_to_string(run.path()).unwrap();
    assert!(text.contains(r#"{"event":"agreed","files":[0,2]}"#), "{text}");
}

#[tokio::test]
async fn what_the_user_agreed_to_lose_still_goes_to_a_trash_if_there_is_one() {
    let places = places(MemoryStorage::default(), &["a"]);
    let run = places.run().await;
    run.work([0].into(), &|_| {}).await.unwrap();
    assert_eq!(outcomes(&run), [done(Way::Trash)]);
}

#[tokio::test]
async fn without_a_connection_the_run_ends_and_can_go_on() {
    let places = places(MemoryStorage::default(), &["a", "b", "c", "d", "e", "f", "g", "h"]);
    let offline = Arc::new(AtomicBool::new(true));
    let source = {
        let offline = offline.clone();
        meddling(&places, move |_| {
            let offline = offline.load(Ordering::Relaxed);
            Box::pin(ready(if offline { Err(Error::Offline("no cable".into())) } else { Ok(()) }))
        })
    };
    let run = places.run_with(source).await;
    assert!(matches!(run.work(HashSet::new(), &|_| {}).await, Err(Error::Offline(_))));
    let open = outcomes(&run).iter().filter(|state| **state == State::Open).count();
    assert!(open >= 8 - AT_ONCE_ONLINE, "the others are not even tried");
    assert_eq!((run.summary().open.files, places.source.paths().len()), (8, 8));
    assert_eq!(logged(&run).error.as_deref(), Some("no connection: no cable"));

    offline.store(false, Ordering::Relaxed);
    work(&run).await;
    assert_eq!(run.summary().trashed.files, 8);
}

#[tokio::test]
async fn the_user_can_stop_and_go_on() {
    let places = places(MemoryStorage::default(), &["a", "b", "c", "d", "e", "f", "g", "h"]);
    let run = places.run().await;
    run.work(HashSet::new(), &|_| run.stop()).await.unwrap();
    let summary = run.summary();
    assert!(summary.open.files > 0 && summary.trashed.files > 0, "{summary:?}");
    assert!(outcomes(&run).iter().all(|state| !matches!(state, State::Begun(_))), "what began came to its end");
    assert!(logged(&run).ended.is_some());

    // Also after Unikat was closed.
    let path = run.path().to_owned();
    drop(run);
    let run = places.resume(&path).await.unwrap();
    assert_eq!(run.summary(), summary);
    work(&run).await;
    assert_eq!(run.summary().trashed.files, 8);
    assert_eq!(places.target.paths().len(), 8);
    logged(&run);
}

/// Lets a run delete one file, and ends it as a crash would in the middle of
/// the next.
async fn crash(places: &Places) -> PathBuf {
    let stuck = Arc::new(Notify::new());
    let source = {
        let stuck = stuck.clone();
        meddling(places, move |file| {
            let (wait, stuck) = (file.path != "a", stuck.clone());
            Box::pin(async move {
                if wait {
                    stuck.notify_one();
                    std::future::pending::<()>().await;
                }
                Ok(())
            })
        })
    };
    let run = places.run_with(source).await;
    // Both go at the same time. The first one has to come to its end, or its
    // line is still being written and keeps the log locked.
    let done = Notify::new();
    let report = |i: usize| {
        if matches!(run.states()[i], State::Done(_)) {
            done.notify_one();
        }
    };
    tokio::select! {
        _ = run.work(HashSet::new(), &report) => unreachable!("it is stuck"),
        _ = futures_util::future::join(stuck.notified(), done.notified()) => {}
    }
    run.path().to_owned()
}

#[tokio::test]
async fn after_a_crash_it_is_clear_what_was_done() {
    let places = places(MemoryStorage::default(), &["a", "b"]);
    let path = crash(&places).await;
    let logs = log::list(&places.logs()).unwrap();
    assert_eq!(logs.entries[0].rest, None, "it was interrupted");
    let before = log::read(&path).unwrap();
    assert!(before.states.contains(&State::Begun(Way::Trash)), "{before:?}");

    // One of them did go, only nobody noted it.
    places.source.remove("b");
    // The crash hit the log itself in the middle of a line.
    let mut text = std::fs::read(&path).unwrap();
    text.extend(br#"{"event":"end","fi"#);
    std::fs::write(&path, text).unwrap();

    let run = places.resume(&path).await.unwrap();
    work(&run).await;
    let b = run.steps().iter().position(|step| step.file().entry.path == "b").unwrap();
    assert_eq!(outcomes(&run)[b], State::Done(Outcome::Presumed(Way::Trash)));
    assert_eq!(run.summary().trashed.files, 2);
    assert_eq!((places.source.paths().len(), places.target.paths().len()), (0, 2));
    logged(&run);
}

#[tokio::test]
async fn a_file_that_was_about_to_go_is_checked_again_after_a_crash() {
    let places = places(MemoryStorage::default(), &["a", "b"]);
    let path = crash(&places).await;
    write(&places.source, "b", "B");
    let run = places.resume(&path).await.unwrap();
    work(&run).await;
    let b = run.steps().iter().position(|step| step.file().entry.path == "b").unwrap();
    assert_eq!(outcomes(&run)[b], left(Why::Changed));
    assert_eq!(places.source.paths(), ["b"]);
}

#[tokio::test]
async fn nothing_goes_that_is_not_in_the_log() {
    let places = places(MemoryStorage::default(), &["a", "b"]);
    // There is no folder for the log: a file has its name.
    std::fs::write(places.logs(), "").unwrap();
    let scope = scope();
    let search = Search::new(&scope, rules(), &[], |place| {
        let storage: Arc<dyn Storage> =
            if place == online("a") { places.source.clone() } else { places.target.clone() };
        ready(Ok(storage))
    });
    let search = search.await.unwrap();
    let plan = search.run(&|_| {}).await.plan();
    assert!(Run::new(&search, scope, rules(), &plan, places.logs()).await.is_err());
    assert_eq!(places.source.paths().len(), 2);
}

/// `/dev/full` refuses everything, like a full disk.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn when_the_disk_is_full_nothing_more_goes() {
    let places = places(MemoryStorage::default(), &["a", "b"]);
    let mut run = places.run().await;
    run.log = Arc::new(Log::open(Path::new("/dev/full")).unwrap());
    assert!(matches!(run.work(HashSet::new(), &|_| {}).await, Err(Error::Log(_))));
    assert_eq!(outcomes(&run), [State::Open, State::Open]);
    assert_eq!(places.source.paths().len(), 2);
}

#[tokio::test]
async fn a_run_that_works_is_not_taken_for_interrupted() {
    let places = places(MemoryStorage::default(), &["a"]);
    let run = places.run().await;
    let (logs, seen) = (places.logs(), Mutex::new(None));
    let path = run.path().to_owned();
    run.work(HashSet::new(), &|_| {
        seen.lock().unwrap().get_or_insert_with(|| (log::list(&logs).unwrap(), Log::open(&path).is_err()));
    })
    .await
    .unwrap();
    assert_eq!(seen.into_inner().unwrap(), Some((log::Logs::default(), true)));
    assert_eq!(log::list(&logs).unwrap().entries.len(), 1);
}

#[tokio::test]
async fn a_damaged_log_is_reported_and_never_used() {
    let places = places(MemoryStorage::default(), &["a", "b"]);
    let run = places.run().await;
    let path = run.path().to_owned();
    drop(run);
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<_> = text.lines().collect();
    for damaged in [
        String::new(),
        format!("{}\n", lines[0]),
        text.replace("\"goes\":[{", "\"goes\":[], \"x\":[{"),
        format!("{text}{{\"event\":\"begin\",\"file\":2,\"way\":\"trash\"}}\n"),
        format!("{text}{{\"event\":\"later\"}}\n"),
    ] {
        std::fs::write(&path, &damaged).unwrap();
        assert!(places.resume(&path).await.is_err(), "{damaged}");
    }
    std::fs::write(&path, "{}\n").unwrap();
    assert_eq!(log::list(&places.logs()).unwrap().unreadable.len(), 1);
    assert_eq!(places.source.paths().len(), 2);
}

#[tokio::test]
async fn a_folder_that_is_synchronized_by_now_is_not_touched() {
    let (pictures, logs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(pictures.path().join("a.jpg"), "a").unwrap();
    let local = Place::Local { folder: pictures.path().to_owned() };
    let scope = Scope::Two { source: local.clone(), target: online("b") };
    let target = Arc::new(MemoryStorage::default());
    write(&target, "a.jpg", "a");
    // The checksums of the storage in memory are made up.
    let source = Arc::new(MemoryStorage::default());
    write(&source, "a.jpg", "a");
    let open = |place: Place| {
        let storage: Arc<dyn Storage> = if place.is_online() { target.clone() } else { source.clone() };
        ready(Ok(storage))
    };
    let search = Search::new(&scope, rules(), &[], open).await.unwrap();
    let plan = search.run(&|_| {}).await.plan();
    let run = Run::new(&search, scope, rules(), &plan, logs.path().to_owned()).await.unwrap();
    let path = run.path().to_owned();
    drop(run);
    let synced = [SyncedFolder { folder: pictures.path().to_owned(), account: None }];
    assert!(matches!(Run::resume(path.clone(), &synced, open).await, Err(Error::Synced)));
    assert!(Run::resume(path, &[], open).await.is_ok());
}

/// The files of the folder, by name.
fn files(folder: &Path) -> Vec<String> {
    let names = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

/// On a disk, with a folder that is gone in between. Nothing gets as far as
/// the trash, which would be the one of the user.
#[tokio::test]
async fn a_drive_that_was_unplugged_ends_the_run() {
    let (dir, logs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (source, target) = (dir.path().join("source"), dir.path().join("target"));
    for folder in [&source, &target] {
        std::fs::create_dir(folder).unwrap();
        std::fs::write(folder.join("a.jpg"), "a").unwrap();
        std::fs::write(folder.join("b.jpg"), "b").unwrap();
    }
    let place = |folder: &Path| Place::Local { folder: folder.to_owned() };
    let scope = Scope::Two { source: place(&source), target: place(&target) };
    let search = Search::new(&scope, rules(), &[], |place| async move {
        let Place::Local { folder } = place else { unreachable!() };
        let storage: Arc<dyn Storage> = Arc::new(LocalStorage::open(folder, &[]).await?);
        Ok(storage)
    });
    let search = search.await.unwrap();
    let comparison: Comparison = search.run(&|_| {}).await;
    let plan = comparison.plan();
    assert!(plan.deletions().iter().all(|deletion| deletion.by() == By::Rule));
    let run = Run::new(&search, scope, rules(), &plan, logs.path().to_owned()).await.unwrap();
    let away = dir.path().join("away");
    std::fs::rename(&target, &away).unwrap();
    assert!(run.work(HashSet::new(), &|_| {}).await.is_err());
    assert_eq!(outcomes(&run), [State::Open, State::Open]);
    assert_eq!(files(&source), ["a.jpg", "b.jpg"]);
}

// Copying and moving

/// A place for transfers, in which something can go wrong.
#[derive(Default)]
struct Other {
    storage: Arc<MemoryStorage>,
    /// What [`Storage::create`] fails with, before it does anything.
    refuses: Mutex<Option<Error>>,
    /// Whether it creates the file and then never answers, as if Unikat was
    /// ended in that moment.
    is_stuck: AtomicBool,
    stuck: Notify,
}

impl Storage for Other {
    fn has_trash(&self) -> bool {
        self.storage.has_trash()
    }
    fn list<'a>(&'a self, report: &'a (dyn Fn(Found) + Send + Sync)) -> BoxFuture<'a, Result<()>> {
        self.storage.list(report)
    }
    fn checksum<'a>(&'a self, file: &'a FileEntry, kind: ChecksumKind) -> BoxFuture<'a, Result<Checksum>> {
        self.storage.checksum(file, kind)
    }
    fn identity<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<FileIdentity>> {
        self.storage.identity(file)
    }
    fn verify<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.storage.verify(file)
    }
    fn trash<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.storage.trash(file)
    }
    fn delete_forever<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.storage.delete_forever(file)
    }
    fn content<'a>(&'a self, file: &'a FileEntry, folder: &'a Path) -> BoxFuture<'a, Result<Content>> {
        self.storage.content(file, folder)
    }
    fn create<'a>(&'a self, new: &'a NewFile, content: &'a Content) -> BoxFuture<'a, Result<FileEntry>> {
        Box::pin(async move {
            if let Some(error) = self.refuses.lock().unwrap().take() {
                return Err(error);
            }
            let created = self.storage.create(new, content).await;
            if self.is_stuck.load(Ordering::Relaxed) {
                self.stuck.notify_one();
                std::future::pending::<()>().await;
            }
            created
        })
    }
}

/// Two places of which the source has files that the target lacks.
struct Missing {
    source: Arc<MemoryStorage>,
    target: Arc<Other>,
    folder: tempfile::TempDir,
}

fn missing(source: MemoryStorage, names: &[&str]) -> Missing {
    names.iter().for_each(|name| write(&source, name, name));
    Missing { source: source.into(), target: Arc::default(), folder: tempfile::tempdir().unwrap() }
}

impl Missing {
    async fn run(&self, kind: Kind) -> Run {
        let scope = scope();
        let search = Search::new(&scope, rules(), &[], |place| self.open(&place)).await.unwrap();
        let mut found = search.run(&|_| {}).await;
        let missing: Vec<_> =
            found.folder_pairs().into_iter().filter_map(|pair| pair.source).flat_map(|side| side.missing).collect();
        assert_eq!(found.transfer(&missing, None, Some(kind)), missing.len());
        Run::new(&search, scope, rules(), &found.plan(), self.folder.path().to_owned()).await.unwrap()
    }

    fn open(&self, place: &Place) -> std::future::Ready<Result<Arc<dyn Storage>>> {
        let storage: Arc<dyn Storage> = if *place == online("a") { self.source.clone() } else { self.target.clone() };
        ready(Ok(storage))
    }

    async fn resume(&self, path: &Path) -> Run {
        Run::resume(path.to_owned(), &[], |place| self.open(&place)).await.unwrap()
    }

    /// The paths on both sides.
    fn paths(&self) -> (Vec<String>, Vec<String>) {
        (self.source.paths(), self.target.storage.paths())
    }

    /// Ends a run as a crash would right after a copy got its name.
    async fn crash_while_copying(&self, kind: Kind) -> PathBuf {
        self.target.is_stuck.store(true, Ordering::Relaxed);
        let run = self.run(kind).await;
        tokio::select! {
            _ = run.work(HashSet::new(), &|_| {}) => unreachable!("it is stuck"),
            () = self.target.stuck.notified() => {}
        }
        self.target.is_stuck.store(false, Ordering::Relaxed);
        let path = run.path().to_owned();
        // On Windows, nobody can read the log while the run has it locked.
        drop(run);
        assert_eq!(log::read(&path).unwrap().states, [State::Copying]);
        path
    }
}

#[tokio::test]
async fn copies_a_file_and_leaves_the_original() {
    let places = missing(MemoryStorage::default(), &["x/a", "x/b"]);
    let run = places.run(Kind::Copy).await;
    assert_eq!(places.paths().1.len(), 0, "preparing changes nothing");
    work(&run).await;
    assert_eq!(places.paths(), (vec!["x/a".into(), "x/b".into()], vec!["x/a".into(), "x/b".into()]));
    assert_eq!(run.summary(), Summary { copied: Total { files: 2, bytes: 6 }, ..Summary::default() });
    let State::Done(Outcome::Copied(copy)) = &run.states()[0] else { panic!("{:?}", run.states()) };
    assert_eq!((&copy.path[..], copy.modified), ("x/a", Timestamp::UNIX_EPOCH));
    let logged = logged(&run);
    assert_eq!((logged.summary(), logged.ended.is_some()), (run.summary(), true));
}

#[tokio::test]
async fn moves_a_file_to_the_other_side_and_the_original_to_the_trash() {
    let places = missing(MemoryStorage::default(), &["a", "b"]);
    let run = places.run(Kind::Move).await;
    let seen = Mutex::new(Vec::new());
    run.work(HashSet::new(), &|i| {
        if let Some(copy) = run.states()[i].copy() {
            seen.lock().unwrap().push((copy.path.clone(), places.source.paths().contains(&copy.path)));
        }
    })
    .await
    .unwrap();
    assert!(seen.into_inner().unwrap().contains(&("a".into(), true)), "the copy is there before the original goes");
    assert_eq!(places.paths(), (vec![], vec!["a".into(), "b".into()]));
    assert_eq!(places.source.trashed().len(), 2);
    assert_eq!(run.summary(), Summary { moved: Total { files: 2, bytes: 2 }, ..Summary::default() });
    logged(&run);
}

#[tokio::test]
async fn a_name_that_was_taken_since_the_search_is_not_overwritten() {
    let places = missing(MemoryStorage::default(), &["x/a.jpg", "x/b.jpg"]);
    let run = places.run(Kind::Move).await;
    write(&places.target.storage, "x/a.jpg", "another picture");
    write(&places.target.storage, "x/a (2).jpg", "a third one");
    // Somebody else copied it already.
    write(&places.target.storage, "x/b.jpg", "x/b.jpg");
    work(&run).await;
    assert_eq!(places.paths(), (vec![], ["x/a (2).jpg", "x/a (3).jpg", "x/a.jpg", "x/b.jpg"].map(Into::into).into()));
    let State::Done(Outcome::Moved { copy, way: Way::Trash }) = &run.states()[0] else { panic!() };
    assert_eq!(copy.path, "x/a (3).jpg", "the log says where it is");
}

#[tokio::test]
async fn an_original_that_changed_or_went_is_not_transferred() {
    let places = missing(MemoryStorage::default(), &["changed", "gone"]);
    let run = places.run(Kind::Move).await;
    write(&places.source, "changed", "CHANGED");
    places.source.remove("gone");
    work(&run).await;
    assert_eq!(outcomes(&run), [left(Why::Changed), left(Why::Gone)]);
    assert_eq!(places.paths(), (vec!["changed".into()], vec![]));
}

/// The original goes only while its copy is there.
#[tokio::test]
async fn an_original_stays_if_its_copy_is_gone_or_the_same_file() {
    for is_same in [false, true] {
        let places = missing(MemoryStorage::default(), &["a"]);
        let run = places.run(Kind::Move).await;
        run.work(HashSet::new(), &|i| {
            if matches!(run.states()[i], State::Copied(_)) {
                if is_same {
                    places.source.identify("a", "one");
                    places.target.storage.identify("a", "one");
                } else {
                    places.target.storage.remove("a");
                }
            }
        })
        .await
        .unwrap();
        let State::Done(Outcome::Stayed { why, .. }) = &run.states()[0] else { panic!("{:?}", run.states()) };
        assert_eq!(*why, if is_same { Why::SameFile } else { Why::NoCopy });
        assert_eq!(places.source.paths(), ["a"]);
        assert_eq!(run.summary().stayed.files, 1);
        logged(&run);
    }
}

#[tokio::test]
async fn what_cannot_be_copied_whole_stays_and_says_why() {
    let places = missing(MemoryStorage::default(), &["a"]);
    for (error, why) in [
        (Error::NotWhole("a".into()), Why::NotWhole),
        (Error::Altered("a".into()), Why::Altered("a".into())),
        (Error::Refused("no".into()), Why::Failed("the server refused: no".into())),
    ] {
        *places.target.refuses.lock().unwrap() = Some(error);
        let run = places.run(Kind::Move).await;
        work(&run).await;
        assert_eq!(outcomes(&run), [left(why)]);
        assert_eq!(places.paths(), (vec!["a".into()], vec![]));
        logged(&run);
    }
}

#[tokio::test]
async fn when_the_other_place_is_full_the_run_ends_and_can_go_on() {
    let places = missing(MemoryStorage::default(), &["a"]);
    *places.target.refuses.lock().unwrap() = Some(Error::Full("a".into()));
    let run = places.run(Kind::Move).await;
    assert!(matches!(run.work(HashSet::new(), &|_| {}).await, Err(Error::Full(_))));
    assert_eq!((outcomes(&run), places.source.paths().len()), (vec![State::Copying], 1));
    work(&run).await;
    assert_eq!(run.summary().moved.files, 1);
}

#[tokio::test]
async fn without_a_trash_the_original_goes_only_if_the_user_agrees() {
    let places = missing(MemoryStorage::without_trash(), &["a", "b"]);
    let run = places.run(Kind::Move).await;
    work(&run).await;
    assert!(run.states().iter().all(State::has_no_trash));
    assert_eq!(places.paths(), (vec!["a".into(), "b".into()], vec!["a".into(), "b".into()]));
    // It is asked for later, when Unikat was closed in between.
    let path = run.path().to_owned();
    drop(run);
    let run = places.resume(&path).await;
    run.work([1].into(), &|_| {}).await.unwrap();
    assert_eq!(places.paths(), (vec!["a".into()], vec!["a".into(), "b".into()]));
    assert!(matches!(outcomes(&run)[1], State::Done(Outcome::Moved { way: Way::Forever, .. })));
    logged(&run);
}

#[tokio::test]
async fn a_copy_is_made_again_if_it_is_not_there_when_the_user_agrees() {
    let places = missing(MemoryStorage::without_trash(), &["a"]);
    let run = places.run(Kind::Move).await;
    work(&run).await;
    write(&places.target.storage, "a", "A");
    run.work([0].into(), &|_| {}).await.unwrap();
    assert_eq!(places.paths(), (vec![], vec!["a".into(), "a (2)".into()]));
    logged(&run);
}

#[tokio::test]
async fn after_a_crash_while_copying_nothing_is_missing_or_there_twice() {
    for kind in [Kind::Copy, Kind::Move] {
        let places = missing(MemoryStorage::default(), &["x/a.jpg"]);
        let path = places.crash_while_copying(kind).await;
        assert_eq!(places.paths(), (vec!["x/a.jpg".into()], vec!["x/a.jpg".into()]));
        let run = places.resume(&path).await;
        work(&run).await;
        assert_eq!(places.target.storage.paths(), ["x/a.jpg"]);
        assert_eq!(places.source.paths().len(), usize::from(kind == Kind::Copy));
        logged(&run);
    }
}

#[tokio::test]
async fn after_a_crash_while_the_original_goes_it_is_clear_that_it_did() {
    let places = missing(MemoryStorage::default(), &["a"]);
    let run = places.run(Kind::Move).await;
    work(&run).await;
    let path = run.path().to_owned();
    drop(run);
    // Takes away the last two lines: that it was done, and the end.
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<_> = text.lines().collect();
    std::fs::write(&path, lines[..lines.len() - 2].join("\n") + "\n").unwrap();
    assert!(matches!(log::read(&path).unwrap().states[..], [State::Removing { way: Way::Trash, .. }]));
    let run = places.resume(&path).await;
    work(&run).await;
    assert_eq!(run.summary().moved.files, 1);
    assert_eq!(places.paths(), (vec![], vec!["a".into()]));
}

#[tokio::test]
async fn stopping_calls_off_a_copy_that_takes_long() {
    let places = missing(MemoryStorage::default(), &["a"]);
    places.target.is_stuck.store(true, Ordering::Relaxed);
    let run = places.run(Kind::Move).await;
    let stop = async {
        places.target.stuck.notified().await;
        run.stop();
    };
    let (worked, ()) = tokio::join!(run.work(HashSet::new(), &|_| {}), stop);
    worked.unwrap();
    assert_eq!((outcomes(&run), run.summary().open.files), (vec![State::Open], 1));
    logged(&run);
    places.target.is_stuck.store(false, Ordering::Relaxed);
    work(&run).await;
    assert_eq!(places.paths(), (vec![], vec!["a".into()]));
}

#[tokio::test]
async fn deletions_come_before_transfers() {
    let places = missing(MemoryStorage::default(), &["only"]);
    write(&places.source, "both", "both");
    write(&places.target.storage, "both", "both");
    let run = places.run(Kind::Move).await;
    work(&run).await;
    assert_eq!(places.source.trashed(), ["both", "only"]);
    let summary = run.summary();
    assert_eq!((summary.trashed.files, summary.moved.files), (1, 1));
}

/// A log of a version that could not transfer anything.
#[tokio::test]
async fn an_older_log_can_still_be_read() {
    let places = places(MemoryStorage::default(), &["a"]);
    let run = places.run().await;
    work(&run).await;
    let path = run.path().to_owned();
    let none = r#""copied":{"files":0,"bytes":0},"moved":{"files":0,"bytes":0},"stayed":{"files":0,"bytes":0},"#;
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(none), "{text}");
    std::fs::write(&path, text.replace(none, "")).unwrap();
    assert_eq!(log::read(&path).unwrap().states, run.states());
    assert_eq!(log::list(&places.logs()).unwrap().entries[0].rest.unwrap().1, run.summary());
}

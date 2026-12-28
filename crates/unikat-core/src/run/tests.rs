use std::future::ready;

use super::*;
use crate::compare::{By, Comparison};
use crate::place::AccountId;
use crate::rules::DeleteIn;
use crate::storage::local::LocalStorage;
use crate::storage::memory::MemoryStorage;
use crate::storage::{Checksum, ChecksumKind, FileEntry, FileIdentity, Found};
use futures_util::future::BoxFuture;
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
    tokio::select! {
        _ = run.work(HashSet::new(), &|_| {}) => unreachable!("it is stuck"),
        () = stuck.notified() => {}
    }
    // Lets the first file come to its end.
    let _ = tokio::time::timeout(std::time::Duration::from_millis(50), std::future::pending::<()>()).await;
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
    assert!(plan.deletions().iter().all(|step| step.by() == By::Rule));
    let run = Run::new(&search, scope, rules(), &plan, logs.path().to_owned()).await.unwrap();
    let away = dir.path().join("away");
    std::fs::rename(&target, &away).unwrap();
    assert!(run.work(HashSet::new(), &|_| {}).await.is_err());
    assert_eq!(outcomes(&run), [State::Open, State::Open]);
    assert_eq!(files(&source), ["a.jpg", "b.jpg"]);
}

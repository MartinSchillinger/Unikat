use std::fs;
use std::future::{Ready, ready};
use std::path::Path;

use jiff::Timestamp;

use super::*;
use crate::place::AccountId;
use crate::rules::{DeleteIn, FileKinds, Keep};
use crate::storage::local::LocalStorage;
use crate::storage::memory::MemoryStorage;
use crate::storage::{Content, NewFile};

/// Two places in memory. They count as two OneDrive accounts, so nothing here
/// touches a disk.
struct Two {
    source: Arc<MemoryStorage>,
    target: Arc<MemoryStorage>,
    rules: RuleSet,
}

fn online(account: &str) -> Place {
    Place::OneDrive { account: AccountId(account.into()), folder: String::new() }
}

fn write(storage: &MemoryStorage, path: &str, content: &str) {
    storage.write(path, content.as_bytes(), Timestamp::UNIX_EPOCH);
}

/// Each file is given as its path and content.
fn two(source: &[(&str, &str)], target: &[(&str, &str)]) -> Two {
    let two = Two { source: Arc::default(), target: Arc::default(), rules: RuleSet::new("test") };
    source.iter().for_each(|(path, content)| write(&two.source, path, content));
    target.iter().for_each(|(path, content)| write(&two.target, path, content));
    two
}

impl Two {
    fn delete_in(mut self, side: DeleteIn) -> Self {
        self.rules.delete_in = side;
        self
    }

    async fn search(&self) -> Search {
        let scope = Scope::Two { source: online("a"), target: online("b") };
        Search::new(&scope, self.rules.clone(), &[], |place| {
            opened(if place == online("a") { &self.source } else { &self.target })
        })
        .await
        .unwrap()
    }

    async fn run(&self) -> Comparison {
        self.search().await.run(&|_| {}).await
    }
}

fn opened<S: Storage + 'static>(storage: &Arc<S>) -> Ready<Result<Arc<dyn Storage>>> {
    ready(Ok(storage.clone()))
}

async fn within(storage: &Arc<MemoryStorage>, keep: Keep) -> Comparison {
    let rules = RuleSet { keep, ..RuleSet::new("test") };
    let search = Search::new(&Scope::One(online("a")), rules, &[], |_| opened(storage)).await.unwrap();
    search.run(&|_| {}).await
}

/// A file as its side and path, such as `s:2024/a.jpg`.
fn show(comparison: &Comparison, id: FileId) -> String {
    let (side, entry) = comparison.file(id);
    format!("{}:{}", if side == Side::Source { 's' } else { 't' }, entry.path)
}

fn show_all(comparison: &Comparison, ids: &[FileId]) -> Vec<String> {
    ids.iter().map(|&id| show(comparison, id)).collect()
}

fn groups(comparison: &Comparison) -> Vec<Vec<String>> {
    comparison.duplicates().iter().map(|duplicate| show_all(comparison, duplicate.copies())).collect()
}

fn deleted(comparison: &Comparison) -> Vec<String> {
    let show =
        |located: &Located| format!("{}:{}", if located.side == Side::Source { 's' } else { 't' }, located.entry.path);
    comparison.plan().deletions().iter().map(|deletion| show(deletion.file())).collect()
}

fn unchecked(comparison: &Comparison) -> Vec<(&str, &Reason)> {
    comparison.unchecked().iter().map(|(_, unchecked)| (&unchecked.path[..], &unchecked.reason)).collect()
}

#[tokio::test]
async fn only_the_content_makes_a_duplicate() {
    let two = two(
        &[("a.jpg", "sand"), ("b.jpg", "snow"), ("only.jpg", "a lagoon")],
        &[("2024/other name.png", "sand"), ("b.jpg", "rain"), ("empty.jpg", "")],
    );
    write(&two.source, "empty.jpg", "");
    let found = two.run().await;
    assert_eq!(groups(&found), [["s:a.jpg", "t:2024/other name.png"]]);
    assert_eq!(found.redundant(), Total { files: 1, bytes: 4 });
    // A file without a second one of its size is not even read.
    assert_eq!(two.source.read(), ["a.jpg", "b.jpg"]);
    assert_eq!(two.source.paths().len() + two.target.paths().len(), 7);
}

#[tokio::test]
async fn progress_ends_when_everything_was_read() {
    let two = two(&[("a", "sand"), ("b", "snow")], &[("a", "sand")]);
    let reports = Mutex::new(Vec::new());
    two.search().await.run(&|progress| reports.lock().unwrap().push(progress)).await;
    let reports = reports.into_inner().unwrap();
    assert!(reports.contains(&Progress::Listed { side: Side::Source, files: 2 }));
    let all = Total { files: 3, bytes: 12 };
    assert_eq!(reports.last(), Some(&Progress::Compared { done: all, of: all }));
}

#[tokio::test]
async fn the_rule_deletes_on_one_side_and_only_what_is_on_both() {
    let files = || {
        two(
            &[("a", "sand"), ("b", "sand"), ("twice", "snow"), ("again", "snow")],
            &[("a", "sand"), ("copy", "sand"), ("else", "rainy")],
        )
    };
    let found = files().delete_in(DeleteIn::Source).run().await;
    assert_eq!(deleted(&found), ["s:a", "s:b"]);
    let plan = found.plan();
    assert_eq!(plan.deletions()[0].stays().len(), 2);
    assert_eq!(plan.deletions()[0].by(), By::Rule);
    assert_eq!((plan.deleted(Side::Source).files, plan.deleted(Side::Target).files), (2, 0));
    // What is only in the source twice is up to the user.
    assert!(matches!(plan.untouched(), [Untouched::Open(copies)] if copies.len() == 2));

    assert_eq!(deleted(&files().delete_in(DeleteIn::Target).run().await), ["t:a", "t:copy"]);
    assert!(deleted(&files().run().await).is_empty());
}

#[tokio::test]
async fn one_copy_stays_within_a_folder() {
    let storage = Arc::new(MemoryStorage::default());
    for (path, content, date) in
        [("Handy/a", "sand", 2), ("Album/a", "sand", 1), ("Album/b", "snow", 1), ("Handy/b", "snow", 1)]
    {
        storage.write(path, content.as_bytes(), Timestamp::from_second(date).unwrap());
    }
    assert_eq!(deleted(&within(&storage, Keep::Oldest).await), ["s:Handy/a"]);
    assert_eq!(deleted(&within(&storage, Keep::InFolder("Handy".into())).await), ["s:Album/a", "s:Album/b"]);
    assert!(deleted(&within(&storage, Keep::InFolder("Hendy".into())).await).is_empty());
    assert!(within(&storage, Keep::Oldest).await.folder_pairs().is_empty());
}

#[tokio::test]
async fn the_user_decides_otherwise_but_never_against_all_copies() {
    let two = two(&[("a", "sand")], &[("a", "sand"), ("b", "sand")]).delete_in(DeleteIn::Source);
    let mut found = two.run().await;
    let copies = found.duplicates()[0].copies().to_vec();
    assert!(!found.decide(0, &[]));
    assert!(!found.decide(0, &[FileId(99)]));
    assert!(!found.decide(1, &copies));
    assert_eq!(deleted(&found), ["s:a"]);

    assert!(found.decide(0, &copies[..1]));
    assert_eq!(deleted(&found), ["t:a", "t:b"]);
    assert_eq!(found.plan().deletions()[0].by(), By::User);
    assert!(found.decide(0, &copies));
    assert!(deleted(&found).is_empty());
    found.leave_open(0);
    assert_eq!(found.duplicates()[0].state(), &State::Open);
    found.reset(0);
    assert_eq!(deleted(&found), ["s:a"]);
}

#[tokio::test]
async fn a_file_reached_in_two_ways_is_no_copy_of_itself() {
    let two = two(&[("2024/a", "sand"), ("b", "snow")], &[("a", "sand"), ("b", "snow")]).delete_in(DeleteIn::Source);
    two.source.identify("2024/a", "one");
    two.target.identify("a", "one");
    let mut found = two.run().await;
    assert_eq!(found.duplicates()[0].state(), &State::SameFile);
    let copies = found.duplicates()[0].copies().to_vec();
    assert!(!found.decide(0, &copies[..1]));
    found.leave_open(0);
    found.reset(0);
    assert_eq!(found.duplicates()[0].state(), &State::SameFile);
    assert_eq!(deleted(&found), ["s:b"]);
    assert_eq!(found.redundant().files, 1);
    assert!(matches!(found.plan().untouched(), [Untouched::SameFile(_)]));
}

#[tokio::test]
async fn nothing_goes_where_one_place_is_synced_with_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let two = two(&[("a", "sand")], &[("a", "sand")]).delete_in(DeleteIn::Source);
    let scope = Scope::Two { source: Place::Local { folder: dir.path().into() }, target: online("b") };
    let search = async |account: &str| {
        let synced = SyncedFolder { folder: dir.path().into(), account: Some(AccountId(account.into())) };
        let open = |place: Place| opened(if place.is_online() { &two.target } else { &two.source });
        Search::new(&scope, two.rules.clone(), &[synced], open).await.unwrap()
    };
    let mut found = search("b").await.run(&|_| {}).await;
    assert!(found.is_synced());
    let copies = found.duplicates()[0].copies().to_vec();
    assert!(!found.decide(0, &copies[..1]));
    assert!(deleted(&found).is_empty());
    // With another account, these are two copies.
    assert_eq!(deleted(&search("a").await.run(&|_| {}).await), ["s:a"]);
}

#[tokio::test]
async fn a_folder_that_is_not_there_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let scope = Scope::One(Place::Local { folder: dir.path().join("gone") });
    let search = Search::new(&scope, RuleSet::new("test"), &[], |_| opened(&Arc::<MemoryStorage>::default()));
    assert!(matches!(search.await.err(), Some(Error::Io(_))));
}

#[tokio::test]
async fn what_cannot_be_read_is_listed_and_nothing_else_happens_to_it() {
    let two = two(&[("a", "sand"), ("b", "snow")], &[("a", "sand"), ("b", "snow")]).delete_in(DeleteIn::Source);
    two.target.break_file("a");
    let found = two.run().await;
    assert_eq!(unchecked(&found), [("a", &Reason::Unreadable("broken".into()))]);
    assert_eq!(deleted(&found), ["s:b"]);
    // It may well be the copy, so the file in the source is not missing.
    let pair = &found.folder_pairs()[0];
    let source = pair.source.as_ref().unwrap();
    assert_eq!((show_all(&found, &source.unclear), source.missing.len()), (vec!["s:a".into()], 0));
    assert_eq!(pair.target.as_ref().unwrap().unchecked, 1);
    assert!(!pair.is_same());
}

/// Compares two folders on this computer, by their names in `dir`.
async fn on_disk(dir: &Path, source: &str, target: &str) -> Comparison {
    let place = |name: &str| Place::Local { folder: dir.join(name) };
    let scope = Scope::Two { source: place(source), target: place(target) };
    let rules = RuleSet { delete_in: DeleteIn::Source, ..RuleSet::new("test") };
    let open = async |place: Place| -> Result<Arc<dyn Storage>> {
        let Place::Local { folder } = place else { panic!("{place:?}") };
        let storage: Arc<dyn Storage> = Arc::new(LocalStorage::open(folder, &[]).await?);
        Ok(storage)
    };
    let search = Search::new(&scope, rules, &[], open).await.unwrap();
    search.run(&|_| {}).await
}

#[tokio::test]
async fn folders_on_this_computer_are_compared() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str, content: &str| {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    };
    write("a/2024/strand.jpg", "sand");
    write("a/2024/only.jpg", "snow");
    write("b/2024/other name.jpg", "sand");
    // One file with two names is no copy.
    write("a/linked.jpg", "a lagoon");
    fs::hard_link(dir.path().join("a/linked.jpg"), dir.path().join("b/linked.jpg")).unwrap();

    let found = on_disk(dir.path(), "a", "b").await;
    assert_eq!(unchecked(&found), []);
    assert_eq!(deleted(&found), ["s:2024/strand.jpg"]);
    assert!(found.duplicates().iter().any(|duplicate| duplicate.state() == &State::SameFile));
    let pair = found.compare_folders(Some("2024"), Some("2024"));
    assert_eq!(show_all(&found, &pair.source.unwrap().missing), ["s:2024/only.jpg"]);

    // Folders that overlap hold the same files, whichever is the source.
    for (source, target) in [("a", "a"), ("a", "a/2024"), ("a/2024", "a")] {
        let found = on_disk(dir.path(), source, target).await;
        assert!(!found.duplicates().is_empty());
        assert!(deleted(&found).is_empty(), "{source} {target}");
    }
}

/// A storage in which something happens between listing and reading.
struct Meddler(MemoryStorage, fn(&MemoryStorage));

impl Storage for Meddler {
    fn has_trash(&self) -> bool {
        true
    }

    fn list<'a>(
        &'a self,
        report: &'a (dyn Fn(Found) + Send + Sync),
    ) -> futures_util::future::BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.0.list(report).await?;
            self.1(&self.0);
            Ok(())
        })
    }

    fn checksum<'a>(
        &'a self,
        file: &'a FileEntry,
        kind: ChecksumKind,
    ) -> futures_util::future::BoxFuture<'a, Result<Checksum>> {
        self.0.checksum(file, kind)
    }

    fn verify<'a>(&'a self, file: &'a FileEntry) -> futures_util::future::BoxFuture<'a, Result<()>> {
        self.0.verify(file)
    }

    fn trash<'a>(&'a self, file: &'a FileEntry) -> futures_util::future::BoxFuture<'a, Result<()>> {
        self.0.trash(file)
    }

    fn delete_forever<'a>(&'a self, file: &'a FileEntry) -> futures_util::future::BoxFuture<'a, Result<()>> {
        self.0.delete_forever(file)
    }

    fn content<'a>(
        &'a self,
        file: &'a FileEntry,
        folder: &'a Path,
    ) -> futures_util::future::BoxFuture<'a, Result<Content>> {
        self.0.content(file, folder)
    }

    fn create<'a>(
        &'a self,
        new: &'a NewFile,
        content: &'a Content,
    ) -> futures_util::future::BoxFuture<'a, Result<FileEntry>> {
        self.0.create(new, content)
    }
}

#[tokio::test]
async fn files_that_change_or_go_during_the_search_are_left_out() {
    let storage = MemoryStorage::default();
    for path in ["a", "b", "changed", "gone"] {
        write(&storage, path, "sand");
    }
    let storage = Arc::new(Meddler(storage, |files| {
        write(files, "changed", "snow");
        files.remove("gone");
    }));
    let rules = RuleSet { keep: Keep::InFolder(String::new()), ..RuleSet::new("test") };
    let search = Search::new(&Scope::One(online("a")), rules, &[], |_| opened(&storage)).await.unwrap();
    let found = search.run(&|_| {}).await;
    assert_eq!(groups(&found), [["s:a", "s:b"]]);
    assert_eq!(unchecked(&found), [("changed", &Reason::Changed), ("gone", &Reason::Changed)]);
}

#[tokio::test]
async fn nothing_is_missing_from_an_incomplete_list() {
    let two = two(&[("a", "sand"), ("b", "a lagoon")], &[("a", "sand"), ("c", "rainy")]);
    two.target.interrupt();
    let found = two.run().await;
    assert!(matches!(found.incomplete(), [(Side::Target, Error::Io(_))]));
    let pair = found.folder_pairs().remove(0);
    let (source, target) = (pair.source.unwrap(), pair.target.unwrap());
    assert_eq!((show_all(&found, &source.unclear), source.missing.len()), (vec!["s:b".into()], 0));
    // The source was listed to the end.
    assert_eq!(show_all(&found, &target.missing), ["t:c"]);
    // What was found twice is there twice.
    assert_eq!(groups(&found), [["s:a", "t:a"]]);
}

#[tokio::test]
async fn rules_narrow_down_what_is_compared() {
    let mut two = two(
        &[("a.jpg", "sand"), ("b.txt", "snow"), ("Tmp/c.jpg", "rain"), ("d.jpg", "ice")],
        &[("a.jpg", "sand"), ("b.txt", "snow"), ("c.jpg", "rain"), ("d.jpg", "ice")],
    );
    two.rules.files = FileKinds::Images;
    two.rules.min_size = 4;
    two.rules.excluded = vec!["tmp".into(), "Tpm".into(), "Bilder/Alt".into()];
    for (path, reason) in [
        ("b.pdf", Reason::NoChecksum),
        ("b.heic", Reason::NoChecksum),
        ("TMP/x.jpg", Reason::NoChecksum),
        ("Bilder", Reason::Excluded),
    ] {
        two.source.add_unchecked(Unchecked { path: path.into(), reason });
    }
    let found = two.run().await;
    assert_eq!(groups(&found), [["s:a.jpg", "t:a.jpg"]]);
    assert_eq!(unchecked(&found), [("b.heic", &Reason::NoChecksum)]);
    assert_eq!(found.unknown_exclusions(), ["Tpm"]);
    // In a list that ends early, it could still have come.
    two.target.interrupt();
    assert!(two.run().await.unknown_exclusions().is_empty());
}

/// Two contents that share the checksum OneDrive gives them, as the test
/// storage computes it: it mixes bytes that are 20 apart.
fn colliding() -> [String; 2] {
    let mut bytes = [b'x'; 64];
    bytes[20] = b'a';
    bytes[60] = b'b';
    let one = String::from_utf8(bytes.to_vec()).unwrap();
    bytes.swap(20, 60);
    [one, String::from_utf8(bytes.to_vec()).unwrap()]
}

#[tokio::test]
async fn comparing_by_bytes_tells_apart_what_shares_a_checksum() {
    let [one, other] = colliding();
    let files = [("a", &one[..]), ("b", "sand")];
    let mut two = two(&files, &[("a", &other), ("b", "sand")]).delete_in(DeleteIn::Source);
    // By checksum alone, they are the same.
    assert_eq!(two.run().await.to_download(), Total::default());
    assert_eq!(deleted(&two.run().await), ["s:a", "s:b"]);

    two.rules.onedrive_check = OneDriveCheck::Bytes;
    let search = two.search().await;
    let mut found = search.run(&|_| {}).await;
    assert_eq!(found.to_download(), Total { files: 4, bytes: 136 });
    let copies = found.duplicates()[0].copies().to_vec();
    assert!(!found.decide(0, &copies[..1]));
    assert!(deleted(&found).is_empty());
    assert!(matches!(found.plan().untouched(), [Untouched::Unconfirmed(_), Untouched::Unconfirmed(_)]));

    let confirmation = search.read(found.unconfirmed(), &|_| {}).await;
    found.confirm(confirmation);
    assert_eq!(found.to_download(), Total::default());
    assert_eq!(deleted(&found), ["s:b"]);
    let source = found.folder_pairs().remove(0).source.unwrap();
    assert_eq!(show_all(&found, &source.missing), ["s:a"]);
}

#[tokio::test]
async fn a_download_that_fails_confirms_nothing() {
    let mut two = two(&[("a", "sand")], &[("a", "sand")]).delete_in(DeleteIn::Source);
    two.rules.onedrive_check = OneDriveCheck::Bytes;
    let search = two.search().await;
    let mut found = search.run(&|_| {}).await;
    two.target.break_file("a");
    let confirmation = search.read(found.unconfirmed(), &|_| {}).await;
    found.confirm(confirmation);
    assert!(found.duplicates().is_empty() && deleted(&found).is_empty());
    assert_eq!(unchecked(&found).len(), 1);
}

/// Two copies on this computer need no download, so they can be decided
/// before.
#[tokio::test]
async fn confirming_keeps_what_was_decided_before() {
    // Only the place is on the disk. Both storages have to sum up in the same
    // way.
    let dir = tempfile::tempdir().unwrap();
    let target = Arc::new(MemoryStorage::default());
    write(&target, "c", "snow");
    let mut rules = RuleSet::new("test");
    rules.onedrive_check = OneDriveCheck::Bytes;
    let source = Arc::new(MemoryStorage::default());
    for (path, content) in [("a", "sand"), ("b", "sand"), ("c", "snow")] {
        write(&source, path, content);
    }
    let local = Place::Local { folder: dir.path().to_owned() };
    let scope = Scope::Two { source: local, target: online("b") };
    let search = Search::new(&scope, rules, &[], |place| opened(if place.is_online() { &target } else { &source }));
    let search = search.await.unwrap();
    let mut found = search.run(&|_| {}).await;
    assert_eq!(groups(&found), [["s:a", "s:b"], ["s:c", "t:c"]]);
    let copies = found.duplicates()[0].copies().to_vec();
    assert!(found.decide(0, &copies[1..]));
    let confirmation = search.read(found.unconfirmed(), &|_| {}).await;
    found.confirm(confirmation);
    assert_eq!(deleted(&found), ["s:a"]);
    assert_eq!(found.duplicates()[1].state(), &State::Open);
}

fn pair_paths(comparison: &Comparison) -> Vec<(Option<String>, Option<String>)> {
    let path = |side: Option<FolderSide>| side.map(|side| side.path);
    comparison.folder_pairs().into_iter().map(|pair| (path(pair.source), path(pair.target))).collect()
}

fn paths(source: Option<&str>, target: Option<&str>) -> (Option<String>, Option<String>) {
    (source.map(Into::into), target.map(Into::into))
}

#[tokio::test]
async fn folders_belong_together_by_path_or_by_half_of_their_files() {
    let two = two(
        &[
            // At the same path, though its umlaut and case are written
            // differently and a better match is elsewhere.
            ("Fru\u{308}hling/a", "1"),
            ("Harz/a", "22"),
            ("Harz/b", "333"),
            ("Ostsee/a", "4444"),
            ("Ostsee/b", "55555"),
            ("Ostsee/c", "666666"),
        ],
        &[
            ("fr\u{fc}hling/x", "7777777"),
            ("Kopie/a", "1"),
            ("Reisen/Harz 2018/a", "22"),
            ("Reisen/Harz 2018/z", "88888888"),
            ("Meer/a", "4444"),
            ("Leer/z", "999999999"),
        ],
    );
    let found = two.run().await;
    assert_eq!(
        pair_paths(&found),
        [
            paths(Some("Fru\u{308}hling"), Some("fr\u{fc}hling")),
            paths(Some("Harz"), Some("Reisen/Harz 2018")),
            // Only a third of it is in `Meer`,
            paths(Some("Ostsee"), None),
            paths(Some("Fru\u{308}hling"), Some("Kopie")),
            paths(None, Some("Leer")),
            // but all of `Meer` is in it.
            paths(Some("Ostsee"), Some("Meer")),
        ]
    );
}

#[tokio::test]
async fn of_equally_good_folders_the_one_with_less_else_belongs() {
    let two = two(
        &[("Harz/a", "1"), ("Harz/b", "22")],
        &[("A/a", "1"), ("A/b", "22"), ("A/c", "333"), ("B/a", "1"), ("B/b", "22"), ("C/a", "1")],
    );
    assert_eq!(pair_paths(&two.run().await)[0], paths(Some("Harz"), Some("B")));
}

#[tokio::test]
async fn a_pair_shows_what_each_folder_lacks() {
    let two = two(
        &[
            ("Garten/a", "1"),
            ("Garten/b", "22"),
            ("Garten/c", "333"),
            ("Garten/copy of a", "1"),
            ("Garten/tief/x", "9"),
        ],
        &[("Garten/a", "1"), ("Archiv/b", "22"), ("Garten/plan", "4444")],
    );
    let found = two.run().await;
    let pair = found.compare_folders(Some("Garten"), Some("Garten"));
    assert!(!pair.is_same());
    let (source, target) = (pair.source.unwrap(), pair.target.unwrap());
    assert_eq!((source.files, source.common, target.files, target.common), (4, 2, 2, 1));
    assert_eq!(show_all(&found, &source.missing), ["s:Garten/c"]);
    assert_eq!(show_all(&found, &target.missing), ["t:Garten/plan"]);
    // What lies elsewhere is not missing, and it says where.
    assert_eq!(show_all(&found, &source.elsewhere), ["s:Garten/b"]);
    assert_eq!(show_all(&found, found.same_content(Side::Target, source.elsewhere[0])), ["t:Archiv/b"]);

    let alone = found.compare_folders(Some("Garten"), None);
    assert_eq!((alone.source.unwrap().elsewhere.len(), alone.target), (3, None));
    assert_eq!(found.compare_folders(Some("gone"), None).source, None);
}

#[tokio::test]
async fn equal_folders_are_the_same() {
    let two = two(&[("Harz/a", "1"), ("Harz/b", "22")], &[("Oker/x", "22"), ("Oker/y", "1")]);
    let found = two.run().await;
    assert!(found.folder_pairs()[0].is_same());
    // One more copy of the same content is a difference in number only.
    write(&two.target, "Oker/z", "1");
    let found = two.run().await;
    let pair = &found.folder_pairs()[0];
    assert!(!pair.is_same() && pair.target.as_ref().unwrap().missing.is_empty());
}

#[tokio::test]
async fn what_may_be_among_the_unchecked_is_not_missing() {
    let source = [("Harz/a.jpg", "1"), ("Harz/b.jpg", "22"), ("Tresor/tief/c.jpg", "333"), ("Oker/d.jpg", "4444")];
    let two = two(&source, &[("Harz/z.jpg", "55555")]);
    for (path, reason) in [
        // The same name somewhere else, and a folder nobody may open.
        ("Neu/B.JPG", Reason::Placeholder),
        ("Tresor", Reason::Unreadable("locked".into())),
    ] {
        two.target.add_unchecked(Unchecked { path: path.into(), reason });
    }
    let found = two.run().await;
    let (mut missing, mut unclear) = (Vec::new(), Vec::new());
    for side in found.folder_pairs().into_iter().filter_map(|pair| pair.source) {
        missing.extend(show_all(&found, &side.missing));
        unclear.extend(show_all(&found, &side.unclear));
    }
    assert_eq!(missing, ["s:Harz/a.jpg", "s:Oker/d.jpg"]);
    assert_eq!(unclear, ["s:Harz/b.jpg", "s:Tresor/tief/c.jpg"]);
}

#[tokio::test]
async fn a_folder_is_found_by_its_files_wherever_it_is() {
    let two = two(
        &[("2024/Fest/a", "1"), ("2024/Fest/b", "22"), ("2024/Fest/c", "333")],
        &[
            ("Events/Sommerfest/a", "1"),
            ("Events/Sommerfest/b", "22"),
            ("Archiv/2024-07/c", "333"),
            ("Vorlagen/fest/x", "4444"),
            ("Sonst/y", "55555"),
        ],
    );
    let found = two.run().await;
    let hits = found.find_folder(Side::Source, "2024/Fest");
    let hits: Vec<_> = hits.iter().map(|hit| (&hit.path[..], hit.common, hit.files, hit.same_name)).collect();
    assert_eq!(
        hits,
        [
            ("Events/Sommerfest", 2, 2, false),
            ("Archiv/2024-07", 1, 1, false),
            // It only has the name.
            ("Vorlagen/fest", 0, 1, true)
        ]
    );
    // The other way round, too.
    assert_eq!(found.find_folder(Side::Target, "Archiv/2024-07")[0].path, "2024/Fest");
    assert!(found.find_folder(Side::Target, "Sonst").is_empty());
    assert!(found.find_folder(Side::Source, "gone").is_empty());
}

/// What is to be transferred, such as `s:a -> x/a`, with a `!` for a move.
fn transfers(comparison: &Comparison) -> Vec<String> {
    let show = |transfer: &Transfer| {
        let from = if transfer.file().side == Side::Source { 's' } else { 't' };
        let kind = if transfer.kind() == Kind::Move { "!" } else { "" };
        format!("{from}:{} -> {}{kind}", transfer.file().entry.path, transfer.to())
    };
    comparison.plan().transfers().iter().map(show).collect()
}

fn id(comparison: &Comparison, shown: &str) -> FileId {
    (0..comparison.files.len()).map(FileId).find(|&id| show(comparison, id) == shown).unwrap()
}

#[tokio::test]
async fn missing_files_are_transferred_in_both_directions() {
    let two = two(
        &[("Garten/a", "1"), ("Garten/b", "22"), ("Garten/tief/c", "333")],
        &[("Garten/a", "1"), ("Garten/plan", "4444")],
    );
    let mut found = two.run().await;
    assert!(found.can_transfer() && found.plan().is_empty());
    let ids = ["s:Garten/a", "s:Garten/b", "s:Garten/tief/c", "t:Garten/plan"].map(|file| id(&found, file));
    // What is there already cannot be missing.
    assert_eq!(found.transfer(&ids[..2], Some("Garten"), Some(Kind::Copy)), 1);
    assert_eq!(found.transfer(&ids[2..3], None, Some(Kind::Move)), 1);
    assert_eq!(found.transfer(&ids[3..], Some("Garten"), Some(Kind::Copy)), 1);
    assert_eq!(ids.map(|id| found.transfer_of(id)), [None, Some(Kind::Copy), Some(Kind::Move), Some(Kind::Copy)]);
    assert_eq!(
        transfers(&found),
        ["s:Garten/b -> Garten/b", "s:Garten/tief/c -> Garten/tief/c!", "t:Garten/plan -> Garten/plan"]
    );
    let plan = found.plan();
    assert_eq!(plan.transferred(Side::Source, Kind::Move), Total { files: 1, bytes: 3 });
    assert_eq!(plan.steps().iter().filter(|step| step.removes()).count(), 1);

    assert_eq!(found.transfer(&ids, None, None), 0);
    assert!(found.plan().is_empty());
}

#[tokio::test]
async fn a_name_that_is_taken_gets_a_number() {
    let mut two = two(
        &[("Harz/a.jpg", "1"), ("Harz/A.JPG", "22"), ("Oker/b.tmp", "333"), ("Oker/c", "4444"), ("Oker/d", "5")],
        // The rules leave out one of them, and one is a folder. They still
        // have their names.
        &[("harz/a (2).jpg", "666666"), ("harz/a.jpg", "7777777"), ("harz/b.tmp", "88888888"), ("harz/c/x", "9")],
    );
    two.rules.excluded = vec!["harz/c".into()];
    two.target.add_unchecked(Unchecked { path: "harz/d".into(), reason: Reason::Link });
    let mut found = two.run().await;
    let ids: Vec<_> = (0..5).map(FileId).collect();
    // `d` could be what is behind the link.
    assert_eq!(found.transfer(&ids, Some("harz"), Some(Kind::Copy)), 4);
    assert_eq!(
        transfers(&found),
        [
            "s:Harz/A.JPG -> harz/A (3).JPG",
            "s:Harz/a.jpg -> harz/a (4).jpg",
            "s:Oker/b.tmp -> harz/b (2).tmp",
            "s:Oker/c -> harz/c (2)"
        ]
    );
    assert!(found.plan().transfers().iter().all(Transfer::is_renamed));
}

#[tokio::test]
async fn a_new_folder_lies_in_the_ones_that_are_there() {
    let two = two(
        &[("Bilder/HARZ/Neu/a", "1"), ("x/b", "22")],
        &[("bilder/Harz/z", "333"), ("X/z", "1234567"), ("x/y", "12345678")],
    );
    let mut found = two.run().await;
    found.transfer(&[FileId(0), FileId(1)], None, Some(Kind::Copy));
    assert_eq!(transfers(&found), ["s:Bilder/HARZ/Neu/a -> bilder/Harz/Neu/a", "s:x/b -> x/b"]);
}

#[tokio::test]
async fn a_file_that_is_deleted_is_not_transferred() {
    let two = two(&[("a", "1"), ("b", "1")], &[("z", "22")]);
    let mut found = two.run().await;
    let [a, b] = [FileId(0), FileId(1)];
    assert_eq!(found.transfer(&[a, b], None, Some(Kind::Move)), 2);
    assert!(found.decide(0, &[b]));
    assert!(found.goes(a));
    assert_eq!((found.transfer_of(a), transfers(&found)), (None, vec!["s:b -> b!".into()]));
    // The deletion comes first, while the copy is still where it was found.
    assert!(matches!(&found.plan().steps()[..], [Step::Delete(_), Step::Transfer(_)]));
}

#[tokio::test]
async fn nothing_is_transferred_where_it_is_not_certain_or_makes_no_sense() {
    let two = two(&[("a", "1")], &[("z", "22")]);
    two.target.interrupt();
    let mut found = two.run().await;
    assert_eq!(found.transfer(&[FileId(0)], None, Some(Kind::Copy)), 0, "the list is not complete");

    let storage = Arc::new(MemoryStorage::default());
    write(&storage, "a", "1");
    let mut found = within(&storage, Keep::Oldest).await;
    assert!(!found.can_transfer());
    assert_eq!(found.transfer(&[FileId(0)], None, Some(Kind::Copy)), 0, "there is only one place");

    // One place lies in the other.
    let place = |folder: &str| Place::OneDrive { account: AccountId("a".into()), folder: folder.into() };
    let scope = Scope::Two { source: place(""), target: place("Bilder") };
    let empty = Arc::new(MemoryStorage::default());
    let search = Search::new(&scope, RuleSet::new("test"), &[], |place| {
        opened(if place == online("a") { &storage } else { &empty })
    });
    let mut found = search.await.unwrap().run(&|_| {}).await;
    assert_eq!(found.transfer(&[FileId(0)], None, Some(Kind::Copy)), 0);
}

#[tokio::test]
async fn the_user_can_say_which_folders_belong_together() {
    let two = two(
        &[("2024/Fest/a", "1"), ("2024/Fest/b", "22"), ("Oker/o", "333")],
        &[("2024/Fest/x", "4444"), ("Events/Sommerfest/a", "1")],
    );
    let mut found = two.run().await;
    let same = paths(Some("2024/Fest"), Some("2024/Fest"));
    assert_eq!(pair_paths(&found)[0], same);
    let b = id(&found, "s:2024/Fest/b");
    found.transfer(&[b], Some("2024/Fest"), Some(Kind::Copy));
    assert!(found.assign(Side::Source, "2024/Fest", "Events/Sommerfest"));
    assert_eq!(found.transfer_of(b), None, "it would go to another folder now");
    let expected = [
        paths(Some("2024/Fest"), Some("Events/Sommerfest")),
        paths(Some("Oker"), None),
        paths(None, Some("2024/Fest")),
    ];
    assert_eq!(pair_paths(&found), expected);
    // Nothing changes if they belong together already.
    found.transfer(&[b], Some("Events/Sommerfest"), Some(Kind::Copy));
    assert!(found.assign(Side::Target, "Events/Sommerfest", "2024/Fest"));
    assert_eq!(found.transfer_of(b), Some(Kind::Copy));
    // From the other side, too. Then the first folder is free again.
    assert!(found.assign(Side::Target, "Events/Sommerfest", "Oker"));
    assert_eq!(found.transfer_of(b), None, "its folder lost the other one");
    assert_eq!(pair_paths(&found), [same, paths(Some("Oker"), Some("Events/Sommerfest"))]);
    assert!(!found.assign(Side::Source, "2024/Fest", "gone"));
}

// Judging one by one

/// Two contents that are on both sides, and one with a third copy.
async fn to_judge() -> Comparison {
    let source = [("a", "sand"), ("b", "snow"), ("c", "rain")];
    let target = [("a", "sand"), ("b", "snow"), ("b (1)", "snow"), ("c", "rain")];
    two(&source, &target).delete_in(DeleteIn::Source).run().await
}

fn pair(judging: &Judging, found: &Comparison) -> Vec<String> {
    judging.pair().map(|pair| show_all(found, &pair)).unwrap_or_default()
}

#[tokio::test]
async fn duplicates_are_judged_one_after_the_other() {
    let mut found = to_judge().await;
    let mut judging = Judging::new(&found, 0..3);
    assert_eq!(pair(&judging, &found), ["s:a", "t:a"]);
    assert!(judging.judge(Choice::Left, &mut found));
    assert_eq!(deleted(&found), ["t:a", "s:b", "s:c"]);
    // The chosen one meets the next. Until all were seen, the rule counts.
    assert_eq!((pair(&judging, &found), judging.to_come()), (vec!["s:b".to_owned(), "t:b".into()], 1));
    assert!(judging.judge(Choice::Right, &mut found));
    assert_eq!(pair(&judging, &found), ["t:b", "t:b (1)"]);
    assert!(judging.has_chosen() && judging.to_come() == 0);
    assert_eq!(deleted(&found), ["t:a", "s:b", "s:c"]);
    assert!(judging.judge(Choice::Left, &mut found));
    assert_eq!(deleted(&found), ["t:a", "s:b", "t:b (1)", "s:c"]);
    // What is skipped is not left to the rule.
    assert!(judging.judge(Choice::Skip, &mut found));
    assert_eq!(deleted(&found), ["t:a", "s:b", "t:b (1)"]);
    assert_eq!(judging.pair(), None);
    assert!(!judging.judge(Choice::Left, &mut found), "all are done");
    let chosen = judging.verdicts().iter().map(|verdict| match verdict {
        Verdict::One(copy) => show(&found, *copy),
        other => format!("{other:?}"),
    });
    assert_eq!(chosen.collect::<Vec<_>>(), ["s:a", "t:b", "Open"]);
}

#[tokio::test]
async fn going_back_makes_everything_as_it_was() {
    let mut found = to_judge().await;
    // The user decided about the first one in the list, and left the last one
    // open.
    let first = found.duplicates()[0].copies()[0];
    assert!(found.decide(0, &[first]));
    found.leave_open(2);
    let before: Vec<_> = found.duplicates().to_vec();
    let mut judging = Judging::new(&found, 0..3);
    assert!(!judging.can_go_back() && !judging.go_back(&mut found));
    let choices = [Choice::Skip, Choice::Right, Choice::Right, Choice::All];
    for choice in choices {
        assert!(judging.judge(choice, &mut found));
    }
    assert_eq!(deleted(&found), ["s:b", "t:b"]);
    assert_eq!(judging.verdicts().last(), Some(&Verdict::All));
    for _ in choices {
        assert!(judging.go_back(&mut found));
    }
    assert_eq!(found.duplicates(), before);
    assert_eq!((pair(&judging, &found), judging.can_go_back()), (vec!["s:a".to_owned(), "t:a".into()], false));
}

/// All copies stay, also those that were not shown yet.
#[tokio::test]
async fn keeping_all_deletes_none_of_them() {
    let mut found = to_judge().await;
    let mut judging = Judging::new(&found, [1]);
    assert!(judging.judge(Choice::All, &mut found));
    assert_eq!(deleted(&found), ["s:a", "s:c"]);
}

#[tokio::test]
async fn only_what_can_be_decided_is_judged() {
    let two = two(&[("a", "sand"), ("b", "snow")], &[("a", "sand"), ("b", "snow")]);
    two.source.identify("a", "one");
    two.target.identify("a", "one");
    let found = two.run().await;
    let judging = Judging::new(&found, [0, 1, 7]);
    assert_eq!((judging.duplicates().len(), pair(&judging, &found)), (1, vec!["s:b".to_owned(), "t:b".into()]));
}

/// Comparing byte by byte changes the positions of the duplicates while the
/// user judges them.
#[tokio::test]
async fn a_verdict_counts_for_its_duplicate_wherever_that_is_by_now() {
    let mut found = to_judge().await;
    let mut judging = Judging::new(&found, 0..3);
    found.duplicates.reverse();
    assert!(judging.judge(Choice::Left, &mut found));
    assert_eq!(deleted(&found), ["s:c", "s:b", "t:a"]);
    // Without the duplicate, nothing else is decided instead.
    found.duplicates.retain(|duplicate| duplicate.copies().len() == 2);
    assert!(!judging.judge(Choice::All, &mut found));
    assert_eq!(judging.verdicts().len(), 1);
}

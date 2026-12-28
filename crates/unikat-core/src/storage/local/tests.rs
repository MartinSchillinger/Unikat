use std::sync::mpsc as channel;
use std::time::Duration;

use tempfile::TempDir;

use super::*;

/// A folder of its own for each test. On Linux it has its own trash too; on
/// the other systems, only the tests called `real_trash` use the trash.
struct Setup {
    _folder: TempDir,
    top: PathBuf,
}

impl Setup {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let top = folder.path().canonicalize().unwrap();
        fs::create_dir(top.join("place")).unwrap();
        Self { _folder: folder, top }
    }

    fn path(&self, path: &str) -> PathBuf {
        path.split('/').fold(self.top.join("place"), |folder, name| folder.join(name))
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Changes the content but neither the size nor the date.
    #[cfg(unix)]
    fn change_secretly(&self, path: &str, content: &str) {
        let path = self.path(path);
        let before = fs::metadata(&path).unwrap();
        assert_eq!(before.len(), content.len() as u64);
        fs::write(&path, content).unwrap();
        self.date(&path, before.modified().unwrap());
    }

    fn date(&self, path: &Path, date: std::time::SystemTime) {
        File::options().write(true).open(path).unwrap().set_modified(date).unwrap();
    }

    async fn open(&self) -> LocalStorage {
        self.open_without(&[]).await
    }

    async fn open_without(&self, excluded: &[&str]) -> LocalStorage {
        let excluded: Vec<_> = excluded.iter().map(|&folder| folder.to_owned()).collect();
        #[cfg(all(unix, not(target_os = "macos")))]
        let trash = Trash::at(self.top.join("trash"));
        #[cfg(any(windows, target_os = "macos"))]
        let trash = Trash::new();
        LocalStorage::open_with(self.top.join("place"), &excluded, trash).await.unwrap()
    }
}

async fn list(storage: &LocalStorage) -> (Vec<FileEntry>, Vec<Unchecked>) {
    let found = Mutex::new((Vec::new(), Vec::new()));
    let report = |item| match item {
        Found::File(file) => found.lock().unwrap().0.push(file),
        Found::Unchecked(unchecked) => found.lock().unwrap().1.push(unchecked),
    };
    storage.list(&report).await.unwrap();
    let (mut files, mut unchecked) = found.into_inner().unwrap();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    unchecked.sort_by(|a, b| a.path.cmp(&b.path));
    (files, unchecked)
}

fn paths(files: &[FileEntry]) -> Vec<&str> {
    files.iter().map(|file| file.path.as_str()).collect()
}

fn unchecked(path: &str, reason: Reason) -> Unchecked {
    Unchecked { path: path.into(), reason }
}

#[tokio::test]
async fn lists_the_files_of_all_folders() {
    let setup = Setup::new();
    for path in ["a.jpg", "2024/Früh ling/b.jpg", "2024/.hidden", "2024/leer.txt"] {
        setup.write(path, if path.ends_with("txt") { "" } else { "photo" });
    }
    fs::create_dir(setup.path("leer")).unwrap();
    let date = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    setup.date(&setup.path("a.jpg"), date);
    let (files, unchecked) = list(&setup.open().await).await;
    assert_eq!(paths(&files), ["2024/.hidden", "2024/Früh ling/b.jpg", "2024/leer.txt", "a.jpg"]);
    assert_eq!(files.iter().map(|file| file.size).collect::<Vec<_>>(), [5, 5, 0, 5]);
    assert_eq!(files[3].modified, Timestamp::from_second(1_700_000_000).unwrap());
    assert_eq!(unchecked, []);
}

#[tokio::test]
async fn more_files_than_are_reported_at_once_all_arrive() {
    let setup = Setup::new();
    for number in 0..BATCH * 2 + 1 {
        setup.write(&format!("{}/{number}.jpg", number % 3), "");
    }
    assert_eq!(list(&setup.open().await).await.0.len(), BATCH * 2 + 1);
}

#[tokio::test]
async fn excluded_folders_are_named_but_not_searched() {
    let setup = Setup::new();
    for path in ["a.jpg", "Bilder/Bildschirmfotos/b.jpg", "Bilder/Bildschirmfotos 2/c.jpg"] {
        setup.write(path, "photo");
    }
    let (files, left_out) = list(&setup.open_without(&["bilder/bildschirmfotos"]).await).await;
    assert_eq!(paths(&files), ["Bilder/Bildschirmfotos 2/c.jpg", "a.jpg"]);
    assert_eq!(left_out, [unchecked("Bilder/Bildschirmfotos", Reason::Excluded)]);
    let (files, left_out) = list(&setup.open_without(&[""]).await).await;
    assert_eq!((files.len(), left_out), (0, vec![unchecked("", Reason::Excluded)]));
}

/// Otherwise a deleted file could count as the copy that stays.
#[tokio::test]
async fn trash_folders_are_left_out() {
    let setup = Setup::new();
    for path in ["a.jpg", "$RECYCLE.BIN/S-1/$R1.jpg", ".Trash-1000/files/a.jpg", "NAS/#recycle/a.jpg"] {
        setup.write(path, "photo");
    }
    let (files, unchecked) = list(&setup.open().await).await;
    assert_eq!((paths(&files), unchecked), (vec!["a.jpg"], vec![]));
}

/// Deleting a file inside would damage the library.
#[tokio::test]
async fn photo_libraries_are_named_but_not_searched() {
    let setup = Setup::new();
    for path in
        ["a.jpg", "Bilder/Fotos.photoslibrary/originals/0/b.jpg", "Alt.PhotoLibrary/c.jpg", "photolibrary/d.jpg"]
    {
        setup.write(path, "photo");
    }
    let (files, libraries) = list(&setup.open().await).await;
    assert_eq!(paths(&files), ["a.jpg", "photolibrary/d.jpg"]);
    let expected = ["Alt.PhotoLibrary", "Bilder/Fotos.photoslibrary"].map(|path| unchecked(path, Reason::PhotoLibrary));
    assert_eq!(libraries, expected);
    for inside in ["Bilder/Fotos.photoslibrary", "Bilder/Fotos.photoslibrary/originals"] {
        let storage = LocalStorage::open(setup.path(inside), &[]).await.unwrap();
        assert_eq!(list(&storage).await, (vec![], vec![unchecked("", Reason::PhotoLibrary)]), "{inside}");
    }
}

#[tokio::test]
async fn a_folder_that_is_gone_is_an_error_and_not_empty() {
    let setup = Setup::new();
    let storage = setup.open().await;
    fs::remove_dir(setup.top.join("place")).unwrap();
    assert!(storage.list(&|_| ()).await.is_err());
    assert!(LocalStorage::open(setup.top.join("place"), &[]).await.is_err());
    fs::write(setup.top.join("file"), "").unwrap();
    assert!(LocalStorage::open(setup.top.join("file"), &[]).await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn links_and_pipes_are_not_followed_or_opened() {
    use std::os::unix::fs::symlink;
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    symlink(setup.path("a.jpg"), setup.path("b.jpg")).unwrap();
    symlink(setup.top.join("place"), setup.path("loop")).unwrap();
    symlink("nowhere", setup.path("broken")).unwrap();
    let pipe = std::process::Command::new("mkfifo").arg(setup.path("pipe")).status().unwrap();
    assert!(pipe.success());
    let (files, links) = list(&setup.open().await).await;
    assert_eq!(paths(&files), ["a.jpg"]);
    assert_eq!(links, ["b.jpg", "broken", "loop"].map(|path| unchecked(path, Reason::Link)));
}

/// macOS takes no such names.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn names_that_are_no_text_are_reported() {
    use std::os::unix::ffi::OsStrExt;
    let setup = Setup::new();
    setup.write("a/b.jpg", "photo");
    fs::write(setup.path("a").join(std::ffi::OsStr::from_bytes(b"\xff.jpg")), "photo").unwrap();
    let (files, bad) = list(&setup.open().await).await;
    assert_eq!(paths(&files), ["a/b.jpg"]);
    assert_eq!(bad, [unchecked("a/\u{fffd}.jpg", Reason::Name)]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_locked_folder_is_reported_and_the_rest_goes_on() {
    use std::os::unix::fs::PermissionsExt;
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    setup.write("tresor/b.jpg", "photo");
    fs::set_permissions(setup.path("tresor"), fs::Permissions::from_mode(0o0)).unwrap();
    let locked = fs::read_dir(setup.path("tresor")).is_err();
    let (files, unchecked) = list(&setup.open().await).await;
    fs::set_permissions(setup.path("tresor"), fs::Permissions::from_mode(0o700)).unwrap();
    if !locked {
        eprintln!("skipped: the administrator may read everything");
        return;
    }
    assert_eq!(paths(&files), ["a.jpg"]);
    assert_eq!(unchecked.len(), 1);
    assert!(matches!(&unchecked[0], Unchecked { path, reason: Reason::Unreadable(_) } if path == "tresor"));
}

#[cfg(windows)]
#[tokio::test]
async fn placeholders_are_reported_and_never_read() {
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    let storage = setup.open().await;
    let file = list(&storage).await.0.remove(0);
    let marked = std::process::Command::new("attrib").arg("+o").arg(setup.path("a.jpg")).status().unwrap();
    assert!(marked.success());
    assert_eq!(list(&storage).await, (vec![], vec![unchecked("a.jpg", Reason::Placeholder)]));
    // It became one after it was found.
    assert!(matches!(storage.checksum(&file, ChecksumKind::Blake3).await, Err(Error::Changed(_))));
}

#[test]
fn icloud_placeholders_are_known_by_their_name() {
    let expected = cfg!(target_os = "macos").then_some("photo.jpg");
    assert_eq!(icloud_name(".photo.jpg.icloud"), expected);
    for name in ["photo.jpg", "photo.icloud", "..icloud", ".icloud"] {
        assert_eq!(icloud_name(name), None, "{name}");
    }
}

#[tokio::test]
async fn checksums_are_the_real_ones() {
    let setup = Setup::new();
    // More than is read at once, and no multiple of it.
    let long: Vec<u8> = (0..PIECE * 2 + 77).map(|i| (i * i / 7 + i * 31) as u8).collect();
    setup.write("abc", "abc");
    setup.write("long", &long);
    let storage = setup.open().await;
    let files = list(&storage).await.0;
    for (file, content) in files.iter().zip([b"abc".as_slice(), &long]) {
        let mut quick = QuickXor::new();
        quick.update(content);
        let quick = Checksum::QuickXor(quick.finish());
        assert_eq!(storage.checksum(file, ChecksumKind::QuickXor).await.unwrap(), quick);
        let blake3 = Checksum::Blake3(blake3::hash(content).into());
        assert_eq!(storage.checksum(file, ChecksumKind::Blake3).await.unwrap(), blake3);
    }
}

#[tokio::test]
async fn a_changed_file_is_left_alone() {
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    let storage = setup.open().await;
    let file = list(&storage).await.0.remove(0);
    storage.checksum(&file, ChecksumKind::Blake3).await.unwrap();
    setup.write("a.jpg", "another photo");
    assert!(matches!(storage.verify(&file).await, Err(Error::Changed(path)) if path == "a.jpg"));
    assert!(matches!(storage.checksum(&file, ChecksumKind::Blake3).await, Err(Error::Changed(_))));
    assert!(matches!(storage.identity(&file).await, Err(Error::Changed(_))));
    assert!(matches!(storage.trash(&file).await, Err(Error::Changed(_))));
    assert!(matches!(storage.delete_forever(&file).await, Err(Error::Changed(_))));
    assert_eq!(fs::read_to_string(setup.path("a.jpg")).unwrap(), "another photo");
}

#[tokio::test]
async fn a_file_that_went_is_gone() {
    let setup = Setup::new();
    setup.write("2024/a.jpg", "photo");
    let storage = setup.open().await;
    let file = list(&storage).await.0.remove(0);
    fs::remove_file(setup.path("2024/a.jpg")).unwrap();
    assert!(matches!(storage.verify(&file).await, Err(Error::Gone(_))));
    fs::remove_dir(setup.path("2024")).unwrap();
    for result in [storage.verify(&file).await, storage.trash(&file).await, storage.delete_forever(&file).await] {
        assert!(matches!(result, Err(Error::Gone(path)) if path == "2024/a.jpg"));
    }
}

/// Some programs put the old date back after a change. Windows does not say
/// so to Unikat, see [`State::of`].
#[cfg(unix)]
#[tokio::test]
async fn a_change_with_the_old_size_and_date_is_noticed() {
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    let storage = setup.open().await;
    let file = list(&storage).await.0.remove(0);
    setup.change_secretly("a.jpg", "PHOTO");
    // The content is unknown, so it could be the same or not.
    assert!(matches!(storage.trash(&file).await, Err(Error::Changed(_))));

    let file = list(&storage).await.0.remove(0);
    storage.checksum(&file, ChecksumKind::Blake3).await.unwrap();
    setup.change_secretly("a.jpg", "Photo");
    assert!(matches!(storage.trash(&file).await, Err(Error::Changed(_))));
    assert_eq!(fs::read_to_string(setup.path("a.jpg")).unwrap(), "Photo");
}

#[cfg(unix)]
#[tokio::test]
async fn other_permissions_do_not_make_another_file() {
    use std::os::unix::fs::PermissionsExt;
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    let storage = setup.open().await;
    let file = list(&storage).await.0.remove(0);
    let checksum = storage.checksum(&file, ChecksumKind::Blake3).await.unwrap();
    // The weaker checksum does not replace the stronger one.
    storage.checksum(&file, ChecksumKind::QuickXor).await.unwrap();
    assert_eq!(storage.0.known()[&file.id].checksum, checksum);
    fs::set_permissions(setup.path("a.jpg"), fs::Permissions::from_mode(0o600)).unwrap();
    storage.verify(&file).await.unwrap();
    storage.verify(&file).await.unwrap();
    // Another one that did not read the file cannot tell.
    assert!(matches!(setup.open().await.verify(&file).await, Err(Error::Changed(_))));
    storage.delete_forever(&file).await.unwrap();
    assert!(!setup.path("a.jpg").exists());
}

/// The file behind the link is the copy that stays, and looks the same.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_became_a_link_is_not_followed() {
    let setup = Setup::new();
    setup.write("one/a.jpg", "photo");
    setup.write("two/a.jpg", "photo");
    let date = fs::metadata(setup.path("two/a.jpg")).unwrap().modified().unwrap();
    setup.date(&setup.path("one/a.jpg"), date);
    let storage = setup.open().await;
    let file = list(&storage).await.0.remove(0);
    storage.checksum(&file, ChecksumKind::Blake3).await.unwrap();
    fs::remove_dir_all(setup.path("one")).unwrap();
    std::os::unix::fs::symlink(setup.path("two"), setup.path("one")).unwrap();
    assert!(matches!(storage.trash(&file).await, Err(Error::Changed(_))));
    assert!(matches!(storage.delete_forever(&file).await, Err(Error::Changed(_))));
    assert!(setup.path("two/a.jpg").exists());
}

#[tokio::test]
async fn one_file_has_one_identity_whichever_way_leads_to_it() {
    let setup = Setup::new();
    setup.write("2024/a.jpg", "photo");
    setup.write("2024/copy.jpg", "photo");
    fs::hard_link(setup.path("2024/a.jpg"), setup.path("2024/link.jpg")).unwrap();
    let (outer, inner) = (setup.open().await, LocalStorage::open(setup.path("2024"), &[]).await.unwrap());
    let (outer_files, inner_files) = (list(&outer).await.0, list(&inner).await.0);
    assert_eq!(paths(&inner_files), ["a.jpg", "copy.jpg", "link.jpg"]);
    let mut identities = Vec::new();
    for (one, other) in outer_files.iter().zip(&inner_files) {
        assert_eq!(one.id, other.id);
        let identity = outer.identity(one).await.unwrap();
        assert_eq!(identity, inner.identity(other).await.unwrap());
        identities.push(identity);
    }
    assert_ne!(identities[0], identities[1]);
    assert_eq!(identities[0], identities[2]);
}

#[tokio::test]
async fn a_file_outside_the_folder_is_not_touched() {
    let setup = Setup::new();
    setup.write("in/a.jpg", "photo");
    setup.write("out/a.jpg", "photo");
    let file = list(&setup.open().await).await.0.remove(1);
    assert_eq!(file.path, "out/a.jpg");
    let storage = LocalStorage::open(setup.path("in"), &[]).await.unwrap();
    assert!(storage.delete_forever(&file).await.is_err());
    assert!(setup.path("out/a.jpg").exists());
}

#[cfg(all(unix, not(target_os = "macos")))]
#[tokio::test]
async fn the_trash_takes_an_unchanged_file() {
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    let storage = setup.open().await;
    assert!(storage.has_trash());
    let file = list(&storage).await.0.remove(0);
    storage.trash(&file).await.unwrap();
    assert!(!setup.path("a.jpg").exists());
    assert_eq!(fs::read_to_string(setup.top.join("trash/files/a.jpg")).unwrap(), "photo");
    assert!(matches!(storage.trash(&file).await, Err(Error::Gone(_))));
}

#[tokio::test]
async fn a_file_is_deleted_for_good_on_request() {
    let setup = Setup::new();
    setup.write("a.jpg", "photo");
    setup.write("b.jpg", "photo");
    let storage = setup.open().await;
    let file = list(&storage).await.0.remove(0);
    storage.delete_forever(&file).await.unwrap();
    assert_eq!(paths(&list(&storage).await.0), ["b.jpg"]);
}

#[tokio::test]
async fn work_stops_when_nobody_waits_for_it() {
    let (started, has_started) = channel::channel();
    let (ended, has_ended) = channel::channel();
    let work = on_thread(move |stop| {
        started.send(()).unwrap();
        while !stop() {
            thread::sleep(Duration::from_millis(1));
        }
        ended.send(()).unwrap();
        Ok(())
    });
    has_started.recv_timeout(Duration::from_secs(10)).unwrap();
    drop(work);
    has_ended.recv_timeout(Duration::from_secs(10)).unwrap();
}

// Creating files

fn new_file(path: &str) -> NewFile {
    let modified = Timestamp::from_second(1_700_000_000).unwrap();
    NewFile { path: path.into(), modified, work: "work-1".into() }
}

fn content(bytes: &[u8]) -> Content {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    Content::new(file, bytes.len() as u64, |_| Ok(()))
}

impl Setup {
    /// Everything that is there, folders and hidden files too.
    fn everything(&self) -> Vec<String> {
        let mut all = Vec::new();
        let mut folders = vec![self.top.join("place")];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let shown = path.strip_prefix(self.top.join("place")).unwrap().to_str().unwrap().replace('\\', "/");
                if path.is_dir() && !path.is_symlink() {
                    folders.push(path);
                }
                all.push(shown);
            }
        }
        all.sort();
        all
    }
}

#[tokio::test]
async fn a_new_file_has_the_content_and_the_date_of_its_original() {
    let setup = Setup::new();
    let long: Vec<u8> = (0..PIECE * 2 + 5).map(|i| (i % 251) as u8).collect();
    setup.write("a.jpg", &long);
    let storage = setup.open().await;
    let original = list(&storage).await.0.remove(0);
    let content = storage.content(&original, Path::new("")).await.unwrap();
    let new = NewFile { modified: original.modified, ..new_file("2024/Früh ling/b.jpg") };
    let entry = storage.create(&new, &content).await.unwrap();
    assert_eq!(fs::read(setup.path("2024/Früh ling/b.jpg")).unwrap(), long);
    let (files, _) = list(&storage).await;
    assert_eq!(files[0], entry);
    assert_eq!((entry.size, entry.modified), (original.size, original.modified));
    storage.verify(&entry).await.unwrap();
    let empty = storage.create(&new_file("leer.txt"), &self::content(b"")).await.unwrap();
    assert_eq!(empty.size, 0);
    assert_eq!(setup.everything(), ["2024", "2024/Früh ling", "2024/Früh ling/b.jpg", "a.jpg", "leer.txt"]);
}

#[tokio::test]
async fn a_new_file_never_overwrites_another() {
    let setup = Setup::new();
    setup.write("a.jpg", "old");
    setup.write("same.jpg", "new");
    fs::create_dir(setup.path("folder")).unwrap();
    let storage = setup.open().await;
    for path in ["a.jpg", "folder"] {
        let result = storage.create(&new_file(path), &content(b"new")).await;
        assert!(matches!(result, Err(Error::Taken(_))), "{result:?}");
    }
    assert_eq!(fs::read(setup.path("a.jpg")).unwrap(), b"old");
    // One with the very same content is what was wanted.
    let before = fs::metadata(setup.path("same.jpg")).unwrap().modified().unwrap();
    storage.create(&new_file("same.jpg"), &content(b"new")).await.unwrap();
    assert_eq!(fs::metadata(setup.path("same.jpg")).unwrap().modified().unwrap(), before);
    assert_eq!(setup.everything(), ["a.jpg", "folder", "same.jpg"]);
}

/// The name is taken in the moment in which the copy is complete.
#[tokio::test]
async fn a_name_that_is_taken_at_the_last_moment_is_not_overwritten() {
    let setup = Setup::new();
    let storage = setup.open().await;
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"new").unwrap();
    let path = setup.path("a.jpg");
    let content = Content::new(file, 3, move |_| Ok(fs::write(&path, "faster")?));
    let result = storage.create(&new_file("a.jpg"), &content).await;
    assert!(matches!(result, Err(Error::Taken(_))), "{result:?}");
    assert_eq!(fs::read(setup.path("a.jpg")).unwrap(), b"faster");
    assert_eq!(setup.everything(), ["a.jpg"]);
}

#[tokio::test]
async fn an_original_that_changes_while_it_is_copied_leaves_nothing_behind() {
    let setup = Setup::new();
    setup.write("a.jpg", "old");
    let storage = setup.open().await;
    let original = list(&storage).await.0.remove(0);
    let content = storage.content(&original, Path::new("")).await.unwrap();
    setup.write("a.jpg", "longer than before");
    let result = storage.create(&new_file("b.jpg"), &content).await;
    assert!(matches!(result, Err(Error::Changed(_))), "{result:?}");
    assert!(matches!(storage.content(&original, Path::new("")).await, Err(Error::Changed(_))));
    assert_eq!(setup.everything(), ["a.jpg"]);
}

#[tokio::test]
async fn what_an_interrupted_copy_left_is_no_file_and_is_replaced() {
    let setup = Setup::new();
    setup.write(".unikat-work-1.part", "hal");
    setup.write(".unikat-work-2.part", "half");
    let storage = setup.open().await;
    assert_eq!(list(&storage).await, (vec![], vec![]));
    storage.create(&new_file("a.jpg"), &content(b"whole")).await.unwrap();
    // The other one can belong to a copy that is still under way.
    assert_eq!(setup.everything(), [".unikat-work-2.part", "a.jpg"]);
}

#[tokio::test]
async fn a_copy_that_is_called_off_leaves_nothing_behind() {
    let setup = Setup::new();
    let storage = setup.open().await;
    let (reached, wait) = channel::channel();
    let (go_on, blocked) = channel::channel::<()>();
    let blocked = Mutex::new(blocked);
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"new").unwrap();
    let content = Content::new(file, 3, move |_| {
        reached.send(()).unwrap();
        blocked.lock().unwrap().recv().ok();
        Ok(())
    });
    let new = new_file("a.jpg");
    let created = tokio::time::timeout(Duration::from_millis(50), storage.create(&new, &content)).await;
    assert!(created.is_err(), "it is still at it");
    wait.recv().unwrap();
    drop(go_on);
    for _ in 0..500 {
        if setup.everything().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{:?} is still there", setup.everything());
}

#[cfg(unix)]
#[tokio::test]
async fn a_new_file_never_lands_outside_the_folder() {
    let setup = Setup::new();
    fs::create_dir(setup.top.join("outside")).unwrap();
    std::os::unix::fs::symlink(setup.top.join("outside"), setup.path("link")).unwrap();
    setup.write("file", "");
    let storage = setup.open().await;
    for path in ["link/a.jpg", "../outside/a.jpg", "file/a.jpg", "x/../../outside/a.jpg", "x/.."] {
        let result = storage.create(&new_file(path), &content(b"new")).await;
        assert!(matches!(result, Err(Error::Io(_))), "{path}: {result:?}");
    }
    assert_eq!(fs::read_dir(setup.top.join("outside")).unwrap().count(), 0);
}

#[test]
fn windows_takes_fewer_names() {
    for name in ["a.jpg", "Früh ling", ".profile", "console.txt", "COM10", "a.b.c"] {
        assert!(is_usable(name, true) && is_usable(name, false), "{name}");
    }
    for name in ["a:b.jpg", "what?.jpg", "con", "NUL.txt", "lpt1.jpg", "end.", "end ", "a\\b", "tab\t"] {
        assert!(!is_usable(name, true) && is_usable(name, false), "{name}");
    }
    for name in ["", ".", "..", "a/b", "a\0b"] {
        assert!(!is_usable(name, true) && !is_usable(name, false), "{name:?}");
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_locked_folder_is_an_error_of_its_file() {
    use std::os::unix::fs::PermissionsExt;
    let setup = Setup::new();
    fs::create_dir(setup.path("locked")).unwrap();
    fs::set_permissions(setup.path("locked"), fs::Permissions::from_mode(0o500)).unwrap();
    // Root may do everything.
    if File::create(setup.path("locked/test")).is_ok() {
        return;
    }
    let result = setup.open().await.create(&new_file("locked/a.jpg"), &content(b"new")).await;
    assert!(matches!(&result, Err(Error::Io(error)) if error.kind() == ErrorKind::PermissionDenied), "{result:?}");
}

fn picture(color: u8) -> Vec<u8> {
    picture::samples::png(300, 200, [color; 3])
}

#[tokio::test]
async fn a_picture_is_of_the_file_that_was_found() {
    let setup = Setup::new();
    setup.write("a.png", picture(1));
    setup.write("film.mov", picture(2));
    setup.write("b.png", "no picture");
    let storage = setup.open().await;
    let files = list(&storage).await.0;
    let [a, b, film] = &files[..] else { panic!("{files:?}") };
    let small = storage.picture(a, PictureSize::Small).await.unwrap();
    assert_eq!((small.width, small.height, small.pixels[0]), (176, 117, 1));
    assert_eq!(storage.picture(a, PictureSize::Large).await.unwrap().width, 300);
    for file in [b, film] {
        let result = storage.picture(file, PictureSize::Small).await;
        assert!(matches!(result, Err(Error::NoPicture(_))), "{result:?}");
    }
    storage.verify(a).await.expect("looking changes nothing");

    setup.write("a.png", picture::samples::png(30, 20, [9; 3]));
    let result = storage.picture(a, PictureSize::Large).await;
    assert!(matches!(result, Err(Error::Changed(_))), "{result:?}");
    fs::remove_file(setup.path("a.png")).unwrap();
    let result = storage.picture(a, PictureSize::Large).await;
    assert!(matches!(result, Err(Error::Gone(_))), "{result:?}");
}

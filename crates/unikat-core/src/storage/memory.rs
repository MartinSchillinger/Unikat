//! A storage in memory, for tests of everything built on [`Storage`].

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;
use jiff::Timestamp;

use super::{Checksum, ChecksumKind, Content, FileEntry, FileIdentity, Found, NewFile, Storage, Unchecked};
use crate::picture::{self, Picture, PictureSize};
use crate::{Error, Result};

#[derive(Debug, Clone)]
struct File {
    content: Vec<u8>,
    modified: Timestamp,
    version: u64,
}

impl File {
    fn entry(&self, path: &str) -> FileEntry {
        FileEntry {
            id: path.to_owned(),
            path: path.to_owned(),
            size: self.content.len() as u64,
            modified: self.modified,
            version: self.version.to_string(),
            checksum: None,
        }
    }
}

#[derive(Debug, Default)]
struct Contents {
    files: BTreeMap<String, File>,
    unchecked: Vec<Unchecked>,
    trashed: Vec<String>,
    /// The identity of files that are reached in several ways, by path.
    same: BTreeMap<String, String>,
    writes: u64,
    unreadable: BTreeSet<String>,
    read: Vec<String>,
    interrupted: bool,
}

/// Files that exist only in memory, by their paths.
#[derive(Debug)]
pub struct MemoryStorage {
    contents: Mutex<Contents>,
    has_trash: bool,
    /// Tells the files of two storages apart that have the same path.
    number: u64,
}

impl Default for MemoryStorage {
    fn default() -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        Self { contents: Mutex::default(), has_trash: true, number: NUMBER.fetch_add(1, Ordering::Relaxed) }
    }
}

impl MemoryStorage {
    /// A place like many network drives.
    pub fn without_trash() -> Self {
        Self { has_trash: false, ..Self::default() }
    }

    /// Adds a file or changes it, as another program would.
    pub fn write(&self, path: &str, content: &[u8], modified: Timestamp) {
        let mut contents = self.contents();
        contents.writes += 1;
        let version = contents.writes;
        contents.files.insert(path.to_owned(), File { content: content.to_vec(), modified, version });
    }

    /// Removes a file, as another program would.
    pub fn remove(&self, path: &str) {
        self.contents().files.remove(path);
    }

    /// Adds something that [`Storage::list`] cannot compare.
    pub fn add_unchecked(&self, unchecked: Unchecked) {
        self.contents().unchecked.push(unchecked);
    }

    /// Lets reading this file fail, as on a broken disk.
    pub fn break_file(&self, path: &str) {
        self.contents().unreadable.insert(path.to_owned());
    }

    /// Lets [`Storage::list`] fail after what it found, as when the server
    /// stops answering.
    pub fn interrupt(&self) {
        self.contents().interrupted = true;
    }

    /// The paths of the files whose content was read so far, sorted.
    pub fn read(&self) -> Vec<String> {
        let mut read = self.contents().read.clone();
        read.sort();
        read
    }

    /// Makes the file at `path` the same file as every other one that is given
    /// this identity, in any storage.
    pub fn identify(&self, path: &str, identity: &str) {
        self.contents().same.insert(path.to_owned(), identity.to_owned());
    }

    /// The paths of the files that are there.
    pub fn paths(&self) -> Vec<String> {
        self.contents().files.keys().cloned().collect()
    }

    /// The paths of the files in the trash, in the order they went there.
    pub fn trashed(&self) -> Vec<String> {
        self.contents().trashed.clone()
    }

    fn contents(&self) -> MutexGuard<'_, Contents> {
        self.contents.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Contents {
    /// The file, if it is still the one that was found.
    fn unchanged(&self, file: &FileEntry) -> Result<&File> {
        let now = self.files.get(&file.id).ok_or_else(|| Error::Gone(file.path.clone()))?;
        if now.version.to_string() == file.version { Ok(now) } else { Err(Error::Changed(file.path.clone())) }
    }
}

/// Not the real algorithms: a checksum here holds the length and the first
/// bytes, so that a failed test shows what it was made of.
fn checksum(content: &[u8], kind: ChecksumKind) -> Checksum {
    fn fill<const N: usize>(content: &[u8]) -> [u8; N] {
        let mut sum = [0; N];
        let length = (content.len() as u64).to_le_bytes();
        for (to, from) in sum.iter_mut().zip(length.iter().chain(content)) {
            *to = *from;
        }
        for (i, byte) in content.iter().enumerate().skip(N - length.len()) {
            sum[i % N] ^= byte.rotate_left((i % 8) as u32);
        }
        sum
    }
    match kind {
        ChecksumKind::QuickXor => Checksum::QuickXor(fill(content)),
        ChecksumKind::Blake3 => Checksum::Blake3(fill(content)),
    }
}

impl Storage for MemoryStorage {
    fn has_trash(&self) -> bool {
        self.has_trash
    }

    fn list<'a>(&'a self, report: &'a (dyn Fn(Found) + Send + Sync)) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (files, unchecked) = {
                let contents = self.contents();
                (contents.files.clone(), contents.unchecked.clone())
            };
            for (path, file) in files {
                report(Found::File(file.entry(&path)));
            }
            unchecked.into_iter().map(Found::Unchecked).for_each(report);
            if self.contents().interrupted {
                return Err(io::Error::from(io::ErrorKind::TimedOut).into());
            }
            Ok(())
        })
    }

    fn checksum<'a>(&'a self, file: &'a FileEntry, kind: ChecksumKind) -> BoxFuture<'a, Result<Checksum>> {
        Box::pin(async move {
            let mut contents = self.contents();
            let sum = checksum(&contents.unchanged(file)?.content, kind);
            if contents.unreadable.contains(&file.path) {
                return Err(io::Error::other("broken").into());
            }
            contents.read.push(file.path.clone());
            Ok(sum)
        })
    }

    fn identity<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<FileIdentity>> {
        Box::pin(async move {
            let contents = self.contents();
            contents.unchanged(file)?;
            Ok(FileIdentity(match contents.same.get(&file.path) {
                Some(identity) => identity.clone(),
                None => format!("{}/{}", self.number, file.id),
            }))
        })
    }

    fn verify<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.contents().unchanged(file).map(|_| ()) })
    }

    fn picture<'a>(&'a self, file: &'a FileEntry, size: PictureSize) -> BoxFuture<'a, Result<Picture>> {
        Box::pin(async move {
            let contents = self.contents();
            let content = &contents.unchanged(file)?.content;
            if contents.unreadable.contains(&file.path) {
                return Err(io::Error::other("broken").into());
            }
            picture::decode(content, size).ok_or_else(|| Error::NoPicture(file.path.clone()))
        })
    }

    fn trash<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut contents = self.contents();
            contents.unchanged(file)?;
            if !self.has_trash {
                return Err(Error::NoTrash(file.path.clone()));
            }
            contents.files.remove(&file.id);
            contents.trashed.push(file.path.clone());
            Ok(())
        })
    }

    fn delete_forever<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut contents = self.contents();
            contents.unchanged(file)?;
            contents.files.remove(&file.id);
            Ok(())
        })
    }

    fn content<'a>(&'a self, file: &'a FileEntry, _: &'a Path) -> BoxFuture<'a, Result<Content>> {
        Box::pin(async move {
            let mut contents = self.contents();
            let content = contents.unchanged(file)?.content.clone();
            if contents.unreadable.contains(&file.path) {
                return Err(io::Error::other("broken").into());
            }
            contents.read.push(file.path.clone());
            let mut copy = tempfile::tempfile()?;
            copy.write_all(&content)?;
            Ok(Content::new(copy, content.len() as u64, |_| Ok(())))
        })
    }

    fn create<'a>(&'a self, new: &'a NewFile, content: &'a Content) -> BoxFuture<'a, Result<FileEntry>> {
        Box::pin(async move {
            let mut bytes = vec![0; usize::try_from(content.size()).expect("it fits in the memory")];
            let mut reader = content.reader()?;
            reader.read(&mut bytes)?;
            reader.finish()?;
            if let Some(there) = self.contents().files.get(&new.path)
                && there.content != bytes
            {
                return Err(Error::Taken(new.path.clone()));
            } else if !self.paths().contains(&new.path) {
                self.write(&new.path, &bytes, new.modified);
            }
            let contents = self.contents();
            Ok(contents.files[&new.path].entry(&new.path))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Reason;

    async fn list(storage: &dyn Storage) -> (Vec<FileEntry>, Vec<Unchecked>) {
        let found = Mutex::new((Vec::new(), Vec::new()));
        storage
            .list(&|item| {
                let mut found = found.lock().unwrap();
                match item {
                    Found::File(file) => found.0.push(file),
                    Found::Unchecked(unchecked) => found.1.push(unchecked),
                }
            })
            .await
            .unwrap();
        found.into_inner().unwrap()
    }

    #[tokio::test]
    async fn lists_files_and_what_cannot_be_compared() {
        let storage = MemoryStorage::default();
        storage.write("2024/strand.jpg", b"sand", Timestamp::UNIX_EPOCH);
        let locked = Unchecked { path: "2024/tresor".into(), reason: Reason::Unreadable("locked".into()) };
        storage.add_unchecked(locked.clone());
        let (files, unchecked) = list(&storage).await;
        assert_eq!((files[0].name(), files[0].size), ("strand.jpg", 4));
        assert_eq!(unchecked, [locked]);
    }

    #[tokio::test]
    async fn equal_content_has_equal_checksums() {
        let storage = MemoryStorage::default();
        let long = [7; 100];
        let mut other = long;
        other[90] = 8;
        for (path, content) in [("a", &long), ("b", &long), ("c", &other)] {
            storage.write(path, content, Timestamp::UNIX_EPOCH);
        }
        let (files, _) = list(&storage).await;
        for kind in [ChecksumKind::QuickXor, ChecksumKind::Blake3] {
            let mut sums = Vec::new();
            for file in &files {
                sums.push(storage.checksum(file, kind).await.unwrap());
            }
            assert_eq!(sums[0], sums[1]);
            assert_ne!(sums[0], sums[2]);
        }
    }

    #[tokio::test]
    async fn a_file_that_changed_or_went_is_left_alone() {
        let storage = MemoryStorage::default();
        storage.write("a.jpg", b"old", Timestamp::UNIX_EPOCH);
        let file = list(&storage).await.0.remove(0);
        // Same size and date, but another content.
        storage.write("a.jpg", b"new", Timestamp::UNIX_EPOCH);
        assert!(matches!(storage.verify(&file).await, Err(Error::Changed(_))));
        assert!(matches!(storage.checksum(&file, ChecksumKind::Blake3).await, Err(Error::Changed(_))));
        assert!(matches!(storage.trash(&file).await, Err(Error::Changed(_))));
        assert!(matches!(storage.delete_forever(&file).await, Err(Error::Changed(_))));
        assert_eq!(storage.paths(), ["a.jpg"]);
        storage.remove("a.jpg");
        assert!(matches!(storage.trash(&file).await, Err(Error::Gone(_))));
    }

    #[tokio::test]
    async fn without_a_trash_a_file_goes_only_for_good_and_on_request() {
        let storage = MemoryStorage::without_trash();
        assert!(!storage.has_trash());
        storage.write("a.jpg", b"a", Timestamp::UNIX_EPOCH);
        let file = list(&storage).await.0.remove(0);
        assert!(matches!(storage.trash(&file).await, Err(Error::NoTrash(_))));
        assert_eq!(storage.paths(), ["a.jpg"]);
        storage.delete_forever(&file).await.unwrap();
        assert!(storage.paths().is_empty() && storage.trashed().is_empty());
    }

    #[tokio::test]
    async fn only_a_file_reached_twice_has_one_identity() {
        let (one, other) = (MemoryStorage::default(), MemoryStorage::default());
        let mut identities = Vec::new();
        for storage in [&one, &other] {
            storage.write("a.jpg", b"a", Timestamp::UNIX_EPOCH);
            storage.write("link.jpg", b"a", Timestamp::UNIX_EPOCH);
            storage.identify("link.jpg", "the same");
            for file in list(storage).await.0 {
                identities.push(storage.identity(&file).await.unwrap());
            }
        }
        assert_ne!(identities[0], identities[2]);
        assert_eq!(identities[1], identities[3]);
    }

    #[tokio::test]
    async fn the_trash_takes_files() {
        let storage = MemoryStorage::default();
        storage.write("a.jpg", b"a", Timestamp::UNIX_EPOCH);
        let file = list(&storage).await.0.remove(0);
        storage.trash(&file).await.unwrap();
        assert!(storage.paths().is_empty());
        assert_eq!(storage.trashed(), ["a.jpg"]);
    }
}

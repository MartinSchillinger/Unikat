//! The files of a folder on this computer, or on a drive it has mounted.

mod trash;

use std::collections::HashMap;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use file_id::FileId;
use futures_channel::{mpsc, oneshot};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use jiff::Timestamp;
use tempfile::{NamedTempFile, TempPath};

use self::trash::Trash;
use super::content::PIECE;
use super::{Checksum, ChecksumKind, Content, FileEntry, FileIdentity, Found, NewFile, Reason, Storage, Unchecked};
use crate::names::{self, Folders, join};
use crate::picture::{self, Picture, PictureSize};
use crate::quick_xor::QuickXor;
use crate::{Error, Result};

/// So many files are reported at once.
const BATCH: usize = 256;

/// How the files are called that are not complete yet, around the name of the
/// work.
const PART: (&str, &str) = (".unikat-", ".part");

/// A folder on this computer.
///
/// Use the same one for searching and for deleting: it remembers the
/// checksums it worked out. If something about a file changed that need not
/// be its content, such as its permissions, it compares the content instead
/// of taking the file for another one. macOS notes in a file when it was last
/// opened, so looking at a picture before deleting its copy is enough.
///
/// Links are reported and not followed. Trash folders are left out: a deleted
/// file must not count as the copy that stays. Libraries of the Photos app are
/// reported and not searched, even if the folder is one or lies in one.
#[derive(Debug, Clone)]
pub struct LocalStorage(Arc<Folder>);

#[derive(Debug)]
struct Folder {
    /// Without links and in the way the system writes it, so that a file has
    /// the same [`FileEntry::id`] from every folder above it.
    root: PathBuf,
    /// The [`drive`] it is on.
    drive: u64,
    excluded: Folders,
    trash: Trash,
    has_trash: bool,
    /// What is known about the content of files, by [`FileEntry::id`].
    known: Mutex<HashMap<String, Known>>,
}

#[derive(Debug)]
struct Known {
    /// The [`FileEntry::version`] that has this checksum.
    version: String,
    checksum: Checksum,
    /// A later version that turned out to have the same content.
    also: Option<String>,
}

impl LocalStorage {
    /// Opens a folder. `excluded` are the folders to leave out, as in
    /// [`RuleSet::excluded`](crate::rules::RuleSet::excluded).
    pub async fn open(folder: PathBuf, excluded: &[String]) -> Result<Self> {
        Self::open_with(folder, excluded, Trash::new()).await
    }

    async fn open_with(folder: PathBuf, excluded: &[String], trash: Trash) -> Result<Self> {
        let excluded = Folders::new(excluded);
        on_thread(move |_| {
            let root = fs::canonicalize(folder)?;
            if !fs::metadata(&root)?.is_dir() {
                return Err(io::Error::from(ErrorKind::NotADirectory).into());
            }
            if root.to_str().is_none() {
                return Err(io::Error::new(ErrorKind::InvalidInput, "the path of the folder is no valid text").into());
            }
            let has_trash = trash.exists_for(&root);
            let drive = drive(&root)?;
            Ok(Self(Arc::new(Folder { root, drive, excluded, trash, has_trash, known: Mutex::default() })))
        })
        .await
    }

    /// Runs work on this folder on a thread of its own.
    fn run<T: Send + 'static>(
        &self,
        file: &FileEntry,
        work: impl FnOnce(&Folder, &FileEntry, Stop<'_>) -> Result<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T>> {
        let (folder, file) = (self.0.clone(), file.clone());
        Box::pin(async move { on_thread(move |stop| work(&folder, &file, stop)).await })
    }
}

/// Whether nobody waits for the result any more.
pub(crate) type Stop<'a> = &'a dyn Fn() -> bool;

/// Starts a thread for work that blocks. The work has to end soon once it is
/// told to stop, which happens when the future is dropped. A drive that does
/// not answer holds up only this thread.
pub(crate) fn on_thread<T: Send + 'static>(
    work: impl FnOnce(Stop<'_>) -> Result<T> + Send + 'static,
) -> impl Future<Output = Result<T>> + Send {
    let (sender, receiver) = oneshot::channel();
    let started = thread::Builder::new().name("files".into()).spawn(move || {
        let result = work(&|| sender.is_canceled());
        // It only fails if nobody waits for the result any more.
        let _ = sender.send(result);
    });
    async move {
        started?;
        receiver.await.unwrap_or_else(|_| Err(io::Error::other("the work on the file stopped unexpectedly").into()))
    }
}

/// Nobody sees it, because it is only returned when nobody waits any more.
fn stopped() -> Error {
    io::Error::from(ErrorKind::Interrupted).into()
}

impl Storage for LocalStorage {
    fn has_trash(&self) -> bool {
        self.0.has_trash
    }

    fn list<'a>(&'a self, report: &'a (dyn Fn(Found) + Send + Sync)) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (sender, mut found) = mpsc::unbounded();
            let folder = self.0.clone();
            let walk = on_thread(move |_| Walk { folder: &folder, sender, batch: Vec::new() }.run());
            while let Some(batch) = found.next().await {
                batch.into_iter().for_each(report);
            }
            walk.await
        })
    }

    fn checksum<'a>(&'a self, file: &'a FileEntry, kind: ChecksumKind) -> BoxFuture<'a, Result<Checksum>> {
        self.run(file, move |folder, file, stop| {
            let (path, now) = folder.unchanged(file, stop)?;
            let checksum = sum_up(&path, &file.path, &now, kind, stop)?;
            folder.remember(file, checksum);
            Ok(checksum)
        })
    }

    fn identity<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<FileIdentity>> {
        self.run(file, |folder, file, stop| {
            let (path, _) = folder.unchanged(file, stop)?;
            Ok(identity(&path, &file.id)?)
        })
    }

    fn verify<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.run(file, |folder, file, stop| folder.unchanged(file, stop).map(|_| ()))
    }

    fn picture<'a>(&'a self, file: &'a FileEntry, size: PictureSize) -> BoxFuture<'a, Result<Picture>> {
        self.run(file, move |folder, file, stop| {
            let none = || Error::NoPicture(file.path.clone());
            if !picture::is_known(file.name()) || file.size > picture::LARGEST_FILE {
                return Err(none());
            }
            let (path, now) = folder.unchanged(file, stop)?;
            let mut content = Vec::new();
            read(&path, &file.path, &now, stop, |piece| content.extend_from_slice(piece))?;
            picture::decode(&content, size).ok_or_else(none)
        })
    }

    fn trash<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.run(file, |folder, file, stop| {
            let (path, _) = folder.unchanged(file, stop)?;
            if stop() {
                return Err(stopped());
            }
            folder.trash.take(&path).map_err(|refused| match refused {
                trash::Refused::NoTrash => Error::NoTrash(file.path.clone()),
                trash::Refused::Failed(error) => error.into(),
            })?;
            // Nobody may believe that it is in the trash if it is not.
            match fs::symlink_metadata(&path) {
                Err(error) if is_gone(&error) => Ok(()),
                Err(error) => Err(error.into()),
                Ok(_) => Err(io::Error::other("the file is still there").into()),
            }
        })
    }

    fn delete_forever<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        self.run(file, |folder, file, stop| {
            let (path, _) = folder.unchanged(file, stop)?;
            if stop() {
                return Err(stopped());
            }
            fs::remove_file(path).map_err(|error| gone_or(error, file))
        })
    }

    fn content<'a>(&'a self, file: &'a FileEntry, _: &'a Path) -> BoxFuture<'a, Result<Content>> {
        self.run(file, |folder, file, stop| {
            let (path, now) = folder.unchanged(file, stop)?;
            let open = File::open(path).map_err(|error| gone_or(error, file))?;
            let (size, shown) = (now.size, file.path.clone());
            let check = move |file: &File| {
                if State::of(&file.metadata()?)? == now { Ok(()) } else { Err(Error::Changed(shown.clone())) }
            };
            check(&open)?;
            Ok(Content::new(open, size, check))
        })
    }

    fn create<'a>(&'a self, new: &'a NewFile, content: &'a Content) -> BoxFuture<'a, Result<FileEntry>> {
        let (folder, new, content) = (self.0.clone(), new.clone(), content.clone());
        Box::pin(on_thread(move |stop| {
            folder.create(&new, &content, stop).map_err(|error| match error {
                Error::Io(error) if matches!(error.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => {
                    Error::Full(new.path.clone())
                }
                error => error,
            })
        }))
    }
}

impl Folder {
    /// The path of the file and its state, if it is still the one that was
    /// found.
    fn unchanged(&self, file: &FileEntry, stop: Stop<'_>) -> Result<(PathBuf, State)> {
        let changed = || Error::Changed(file.path.clone());
        let path = PathBuf::from(&file.id);
        let parent = path.parent().filter(|parent| parent.starts_with(&self.root)).ok_or_else(changed)?;
        // If a folder on the way was replaced by a link, this can be the very
        // file that is meant to stay.
        if fs::canonicalize(parent).map_err(|error| gone_or(error, file))? != parent {
            return Err(changed());
        }
        let metadata = fs::symlink_metadata(&path).map_err(|error| gone_or(error, file))?;
        let now = State::of(&metadata)?;
        // Reading a placeholder would download it.
        if !metadata.is_file() || is_placeholder(&metadata) || !now.may_be(file) {
            return Err(changed());
        }
        if now.version() == file.version || self.has_known_content(file, &path, &now, stop)? {
            Ok((path, now))
        } else {
            Err(changed())
        }
    }

    /// See [`Storage::create`].
    fn create(&self, new: &NewFile, content: &Content, stop: Stop<'_>) -> Result<FileEntry> {
        // An unplugged drive can leave an empty folder behind, on another one.
        if drive(&self.root)? != self.drive {
            return Err(Error::Away);
        }
        let folder = self.folder_for(names::parent(&new.path))?;
        let name = names::name(&new.path);
        if !is_usable(name, cfg!(windows)) {
            return Err(unusable(name));
        }
        let path = folder.join(name);
        if let Some(there) = self.look_at_taken(&path, new, content, stop)? {
            return Ok(there);
        }

        let part = folder.join(format!("{}{}{}", PART.0, new.work, PART.1));
        // What an attempt before this one left.
        match fs::remove_file(&part) {
            Err(error) if !is_gone(&error) => return Err(error.into()),
            _ => {}
        }
        let file = File::options().read(true).write(true).create_new(true).open(&part)?;
        // From here on, it is removed again if anything fails.
        let mut part = NamedTempFile::from_parts(file, TempPath::try_from_path(part)?);
        let mut reader = content.reader()?;
        let mut piece = vec![0; PIECE];
        loop {
            if stop() {
                return Err(stopped());
            }
            match reader.read(&mut piece)? {
                0 => break,
                read => part.write_all(&piece[..read])?,
            }
        }
        let sums = reader.finish()?;
        let file = part.as_file();
        file.set_modified(new.modified.try_into().map_err(io::Error::other)?)?;
        file.sync_all()?;
        let written = Content::new(file.try_clone()?, content.size(), |_| Ok(()));
        if written.sums(stop)? != sums {
            return Err(io::Error::new(ErrorKind::InvalidData, "the copy is not the same as its original").into());
        }
        drop(written);
        match part.persist_noclobber(&path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => return Err(Error::Taken(new.path.clone())),
            Err(error) => return Err(error.error.into()),
        }
        // Otherwise a power cut can take away the new name. Not every drive can
        // do this, and there is nothing else to try then.
        #[cfg(unix)]
        File::open(&folder).and_then(|folder| folder.sync_all()).ok();
        let entry = self.entry(&path, &new.path)?;
        self.remember(&entry, Checksum::Blake3(sums.blake3));
        Ok(entry)
    }

    /// The folder for a new file, which is created if it is not there. Fails if
    /// that would lead out of this one.
    fn folder_for(&self, path: &str) -> Result<PathBuf> {
        let mut folder = self.root.clone();
        for name in path.split('/').filter(|name| !name.is_empty()) {
            if !is_usable(name, cfg!(windows)) {
                return Err(unusable(name));
            }
            let next = folder.join(name);
            match fs::create_dir(&next) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
                _ => {}
            }
            // The system may write the name in another way, but it must not be
            // a link to somewhere else.
            let real = fs::canonicalize(&next)?;
            let same_name = real.file_name().and_then(|name| name.to_str()).map(names::key) == Some(names::key(name));
            if real.parent() != Some(&folder) || !same_name || !real.is_dir() {
                return Err(
                    io::Error::new(ErrorKind::NotADirectory, format!("{name} is no folder of this place")).into()
                );
            }
            folder = real;
        }
        Ok(folder)
    }

    /// What has the name of a new file already: nothing, or the very same
    /// content.
    fn look_at_taken(
        &self,
        path: &Path,
        new: &NewFile,
        content: &Content,
        stop: Stop<'_>,
    ) -> Result<Option<FileEntry>> {
        let metadata = match fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            metadata => metadata?,
        };
        // Reading a placeholder would download it.
        if metadata.is_file() && !is_placeholder(&metadata) && metadata.len() == content.size() {
            let now = State::of(&metadata)?;
            let there = sum_up(path, &new.path, &now, ChecksumKind::Blake3, stop)?;
            if there == content.sums(stop)?.get(ChecksumKind::Blake3) {
                let entry = self.entry(path, &new.path)?;
                self.remember(&entry, there);
                return Ok(Some(entry));
            }
        }
        Err(Error::Taken(new.path.clone()))
    }

    /// A file as it is now.
    fn entry(&self, path: &Path, shown: &str) -> Result<FileEntry> {
        let state = State::of(&fs::symlink_metadata(path)?)?;
        let id = path.to_str().ok_or_else(|| io::Error::from(ErrorKind::InvalidData))?.to_owned();
        Ok(FileEntry {
            id,
            path: shown.to_owned(),
            size: state.size,
            modified: state.modified,
            version: state.version(),
            checksum: None,
        })
    }

    /// Whether the file has the content it had as `file`, although its version
    /// is another one.
    fn has_known_content(&self, file: &FileEntry, path: &Path, now: &State, stop: Stop<'_>) -> Result<bool> {
        let checksum = match self.known().get(&file.id) {
            Some(known) if known.version == file.version => {
                if known.also == Some(now.version()) {
                    return Ok(true);
                }
                known.checksum
            }
            _ => return Ok(false),
        };
        let same = sum_up(path, &file.path, now, checksum.kind(), stop)? == checksum;
        if same && let Some(known) = self.known().get_mut(&file.id) {
            known.also = Some(now.version());
        }
        Ok(same)
    }

    fn remember(&self, file: &FileEntry, checksum: Checksum) {
        let mut known = self.known();
        // Files made for it can share the checksum of OneDrive.
        let stronger = known
            .get(&file.id)
            .is_some_and(|known| known.version == file.version && known.checksum.kind() == ChecksumKind::Blake3);
        if !stronger {
            known.insert(file.id.clone(), Known { version: file.version.clone(), checksum, also: None });
        }
    }

    fn known(&self) -> MutexGuard<'_, HashMap<String, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether a file can have this name here. Windows takes some of the others
/// for something else, such as a device.
fn is_usable(name: &str, windows: bool) -> bool {
    if matches!(name, "" | "." | "..") || name.contains(['/', '\0']) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let is_device = matches!(&stem[..], "CON" | "PRN" | "AUX" | "NUL")
        || (["COM", "LPT"].iter().any(|port| stem.starts_with(port)) && stem.chars().count() == 4);
    let is_special = |c: char| c.is_control() || r#"<>:"\|?*"#.contains(c);
    !windows || !(is_device || name.contains(is_special) || name.ends_with(['.', ' ']))
}

fn unusable(name: &str) -> Error {
    io::Error::new(ErrorKind::InvalidFilename, format!("{name} is no possible name on this system")).into()
}

/// Whether this is a file that a copy of Unikat has not completed yet.
fn is_part(name: &str) -> bool {
    name.starts_with(PART.0) && name.ends_with(PART.1)
}

fn is_gone(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn gone_or(error: io::Error, file: &FileEntry) -> Error {
    if is_gone(&error) { Error::Gone(file.path.clone()) } else { error.into() }
}

/// What shows that a file changed, without reading it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    size: u64,
    modified: Timestamp,
    /// Changes also when a program puts the old date back after a change, and
    /// when a file is replaced. But it can change without a new content.
    other: i128,
}

impl State {
    fn of(metadata: &Metadata) -> io::Result<Self> {
        let modified = Timestamp::try_from(metadata.modified()?).map_err(io::Error::other)?;
        #[cfg(unix)]
        let other = {
            use std::os::unix::fs::MetadataExt;
            i128::from(metadata.ctime()) * 1_000_000_000 + i128::from(metadata.ctime_nsec())
        };
        // Windows knows such a time too, but the standard library does not
        // give it out yet (`windows_change_time`). The time of creation at
        // least shows that a file was replaced.
        #[cfg(windows)]
        let other = i128::from(std::os::windows::fs::MetadataExt::creation_time(metadata));
        Ok(Self { size: metadata.len(), modified, other })
    }

    fn version(&self) -> String {
        format!("{}-{}", self.modified.as_nanosecond(), self.other)
    }

    /// Whether the content can still be that of `file`.
    fn may_be(&self, file: &FileEntry) -> bool {
        (self.size, self.modified) == (file.size, file.modified)
    }
}

/// The checksum of a file that is in the state `now`.
fn sum_up(path: &Path, shown: &str, now: &State, kind: ChecksumKind, stop: Stop<'_>) -> Result<Checksum> {
    let mut sum = Sum::new(kind);
    read(path, shown, now, stop, |piece| sum.update(piece))?;
    Ok(sum.finish())
}

/// Reads a file that is in the state `now`, piece by piece. Fails if it
/// changes before the last byte is read.
fn read(path: &Path, shown: &str, now: &State, stop: Stop<'_>, mut take: impl FnMut(&[u8])) -> Result<()> {
    let changed = || Error::Changed(shown.to_owned());
    let mut file =
        File::open(path).map_err(|error| if is_gone(&error) { Error::Gone(shown.to_owned()) } else { error.into() })?;
    if State::of(&file.metadata()?)? != *now {
        return Err(changed());
    }
    let mut piece = vec![0; PIECE];
    let mut length = 0;
    loop {
        if stop() {
            return Err(stopped());
        }
        match file.read(&mut piece) {
            Ok(0) => break,
            Ok(read) => {
                take(&piece[..read]);
                length += read as u64;
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    if length != now.size || State::of(&file.metadata()?)? != *now {
        return Err(changed());
    }
    Ok(())
}

enum Sum {
    QuickXor(QuickXor),
    Blake3(Box<blake3::Hasher>),
}

impl Sum {
    fn new(kind: ChecksumKind) -> Self {
        match kind {
            ChecksumKind::QuickXor => Sum::QuickXor(QuickXor::new()),
            ChecksumKind::Blake3 => Sum::Blake3(Box::default()),
        }
    }

    fn update(&mut self, content: &[u8]) {
        match self {
            Sum::QuickXor(sum) => sum.update(content),
            Sum::Blake3(sum) => {
                sum.update(content);
            }
        }
    }

    fn finish(self) -> Checksum {
        match self {
            Sum::QuickXor(sum) => Checksum::QuickXor(sum.finish()),
            Sum::Blake3(sum) => Checksum::Blake3(sum.finalize().into()),
        }
    }
}

/// Which file this is on this computer.
fn identity(path: &Path, id: &str) -> io::Result<FileIdentity> {
    if numbers_are_made_up(path)? {
        return Ok(FileIdentity(format!("local-path {id}")));
    }
    let (volume, file) = match file_id::get_file_id(path)? {
        FileId::Inode { device_id, inode_number } => (device_id, inode_number.into()),
        FileId::LowRes { volume_serial_number, file_index } => (volume_serial_number.into(), file_index.into()),
        FileId::HighRes { volume_serial_number, file_id } => (volume_serial_number, file_id),
    };
    if file == 0 || file == u128::MAX {
        return Err(io::Error::new(ErrorKind::Unsupported, "the drive does not number its files"));
    }
    Ok(FileIdentity(format!("local {volume} {file}")))
}

/// Linux makes up the numbers of files on drives that have none, and makes up
/// another one when it has forgotten the first. The path is right there: a
/// file on such a drive has only one, or else its number is a real one.
#[cfg(all(unix, not(target_os = "macos")))]
fn numbers_are_made_up(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    const FAT: u64 = 0x4d44;
    const EXFAT: u64 = 0x2011_bab0;
    const FUSE: u64 = 0x6573_5546;
    let kind = rustix::fs::statfs(path)?.f_type as u64 & 0xffff_ffff;
    Ok([FAT, EXFAT, FUSE].contains(&kind) && fs::symlink_metadata(path)?.nlink() <= 1)
}

#[cfg(any(windows, target_os = "macos"))]
fn numbers_are_made_up(_: &Path) -> io::Result<bool> {
    Ok(false)
}

/// Whether the content is only in the cloud, so that reading the file would
/// download it.
fn is_placeholder(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        let attributes = std::os::windows::fs::MetadataExt::file_attributes(metadata);
        attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
    #[cfg(target_os = "macos")]
    {
        const DATALESS: u32 = 0x4000_0000;
        std::os::macos::fs::MetadataExt::st_flags(metadata) & DATALESS != 0
    }
    // Services for Linux keep whole files or show a drive.
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = metadata;
        false
    }
}

/// Whether a folder is a library of Photos, or of iPhoto before it. macOS shows
/// it as one file, but it can also lie on a drive that another system reads.
fn is_photo_library(name: &str) -> bool {
    const ENDINGS: [&str; 3] = ["photoslibrary", "photolibrary", "migratedphotolibrary"];
    name.rsplit_once('.').is_some_and(|(_, ending)| ENDINGS.iter().any(|known| known.eq_ignore_ascii_case(ending)))
}

/// Before macOS 14, iCloud leaves a small `.photo.jpg.icloud` in place of
/// `photo.jpg` when that is only in the cloud.
fn icloud_name(name: &str) -> Option<&str> {
    let name = name.strip_prefix('.')?.strip_suffix(".icloud")?;
    (cfg!(target_os = "macos") && !name.is_empty()).then_some(name)
}

/// Goes through a folder and everything below it.
struct Walk<'a> {
    folder: &'a Folder,
    sender: mpsc::UnboundedSender<Vec<Found>>,
    batch: Vec<Found>,
}

impl Walk<'_> {
    fn run(mut self) -> Result<()> {
        let Folder { root, excluded, .. } = self.folder;
        let before = drive(root)?;
        if excluded.contain("") {
            self.unchecked(String::new(), Reason::Excluded);
        } else if root.iter().any(|name| name.to_str().is_some_and(is_photo_library)) {
            self.unchecked(String::new(), Reason::PhotoLibrary);
        } else {
            let mut folders = vec![(root.clone(), String::new())];
            while let Some((folder, path)) = folders.pop() {
                self.read_folder(&folder, &path, &mut folders)?;
            }
        }
        // An unplugged drive can leave an empty folder behind, and then its
        // files would seem to be missing.
        if drive(root)? != before {
            return Err(io::Error::new(ErrorKind::NotFound, "the drive went away during the search").into());
        }
        self.send();
        Ok(())
    }

    fn read_folder(&mut self, folder: &Path, path: &str, folders: &mut Vec<(PathBuf, String)>) -> Result<()> {
        let mut read = || -> io::Result<()> {
            for entry in fs::read_dir(folder)? {
                let entry = entry?;
                if self.sender.is_closed() {
                    break;
                }
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    self.unchecked(join(path, &name.to_string_lossy()), Reason::Name);
                    continue;
                };
                let path = join(path, name);
                match self.look_at(&entry, name, &path) {
                    Ok(Some(Next::Folder)) => folders.push((entry.path(), path)),
                    Ok(Some(Next::Report(found))) => self.report(found),
                    Ok(None) => {}
                    Err(error) => self.unchecked(path, Reason::Unreadable(error.to_string())),
                }
            }
            Ok(())
        };
        let result = read();
        if self.sender.is_closed() {
            return Err(stopped());
        }
        match result {
            // Without its own folder, nothing is known about the place.
            Err(error) if path.is_empty() => Err(error.into()),
            Err(error) => {
                self.unchecked(path.to_owned(), Reason::Unreadable(error.to_string()));
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// `None` for what holds no files of the place.
    fn look_at(&self, entry: &fs::DirEntry, name: &str, path: &str) -> io::Result<Option<Next>> {
        let unchecked =
            |path: &str, reason| Ok(Some(Next::Report(Found::Unchecked(Unchecked { path: path.to_owned(), reason }))));
        let kind = entry.file_type()?;
        if !kind.is_file() && self.folder.excluded.contain(path) {
            return unchecked(path, Reason::Excluded);
        }
        if kind.is_symlink() {
            return unchecked(path, Reason::Link);
        }
        if kind.is_dir() && is_photo_library(name) {
            return unchecked(path, Reason::PhotoLibrary);
        }
        if kind.is_dir() {
            return Ok((!trash::is_trash(name, &entry.path())).then_some(Next::Folder));
        }
        // Pipes, sockets and devices have no content to compare, and opening
        // one can wait forever.
        if !kind.is_file() {
            return Ok(None);
        }
        // It can have the content of a whole file, but nobody may rely on it.
        if is_part(name) {
            return Ok(None);
        }
        if let Some(real) = icloud_name(name) {
            return unchecked(&join(names::parent(path), real), Reason::Placeholder);
        }
        let mut metadata = entry.metadata()?;
        if is_placeholder(&metadata) {
            return unchecked(path, Reason::Placeholder);
        }
        if cfg!(windows) {
            // Folders there can hold an old size and date of a file. Only now
            // that it is no placeholder may the file itself be opened.
            metadata = fs::symlink_metadata(entry.path())?;
        }
        let state = State::of(&metadata)?;
        let id = entry.path().into_os_string().into_string().map_err(|_| io::Error::from(ErrorKind::InvalidData))?;
        Ok(Some(Next::Report(Found::File(FileEntry {
            id,
            path: path.to_owned(),
            size: state.size,
            modified: state.modified,
            version: state.version(),
            checksum: None,
        }))))
    }

    fn unchecked(&mut self, path: String, reason: Reason) {
        self.report(Found::Unchecked(Unchecked { path, reason }));
    }

    fn report(&mut self, found: Found) {
        self.batch.push(found);
        if self.batch.len() >= BATCH {
            self.send();
        }
    }

    fn send(&mut self) {
        // It only fails if nobody listens any more, which `read_folder` sees.
        let _ = self.sender.unbounded_send(std::mem::take(&mut self.batch));
    }
}

enum Next {
    Folder,
    Report(Found),
}

/// The drive a folder is on, as far as that can change while the folder keeps
/// its path. Elsewhere, the folder of an unplugged drive is gone.
fn drive(folder: &Path) -> io::Result<u64> {
    let metadata = fs::metadata(folder)?;
    #[cfg(unix)]
    return Ok(std::os::unix::fs::MetadataExt::dev(&metadata));
    #[cfg(windows)]
    return Ok(u64::from(metadata.is_dir()));
}

#[cfg(test)]
mod tests;

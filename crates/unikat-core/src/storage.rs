//! The files of a place, behind one interface.
//!
//! Searching, comparing and deleting never touch a disk or a server
//! directly. They ask the [`Storage`] of the place, so they work the same
//! for this computer and for OneDrive.
//!
//! Between finding a file and deleting it, anything can happen to it. So
//! whatever changes a file takes the [`FileEntry`] it was found as, and a
//! storage must leave the file alone with [`Error::Changed`] if its
//! [`version`](FileEntry::version) is another one by then.
//!
//! [`Error::Changed`]: crate::Error::Changed

mod content;
pub mod local;
#[cfg(any(test, feature = "test-support"))]
pub mod memory;

use futures_util::future::BoxFuture;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub use content::{Content, Reader, Sums};

use std::path::Path;

use crate::picture::{Picture, PictureSize};
use crate::{Error, Result};

/// A file as it was when it was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// How the storage finds the file again. Opaque to everybody else.
    pub id: String,
    /// The path from the top of the place, with `/` between the names on
    /// every system. A file whose name is no valid text is reported as
    /// [`Reason::Name`] instead, since two such names could look the same.
    pub path: String,
    pub size: u64,
    pub modified: Timestamp,
    /// Changes whenever the content does. Opaque: it can only be compared
    /// with another version of the same file.
    pub version: String,
    /// The checksum, where the storage knows it without reading the file.
    pub checksum: Option<Checksum>,
}

impl FileEntry {
    /// The name without the folders in front.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// The ways to sum up the content of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChecksumKind {
    /// What OneDrive computes for every file, in private and business
    /// accounts. Not cryptographic: files made for it can share one.
    QuickXor,
    /// For places on this computer.
    Blake3,
}

/// A checksum. Those of different kinds are never equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checksum {
    QuickXor([u8; 20]),
    Blake3([u8; 32]),
}

impl Checksum {
    pub fn kind(self) -> ChecksumKind {
        match self {
            Checksum::QuickXor(_) => ChecksumKind::QuickXor,
            Checksum::Blake3(_) => ChecksumKind::Blake3,
        }
    }
}

/// Why a file could not be compared. It is listed for the user, and never
/// counts as missing on its side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// Only a placeholder of a cloud service is on this computer. Unikat
    /// does not download it unasked.
    Placeholder,
    /// The storage knows no checksum for it.
    NoChecksum,
    /// The name is no valid text, or none that a file can have on every
    /// system.
    Name,
    /// A folder or file that somebody else has shared. The rules leave those
    /// out.
    Shared,
    /// It changed or went while the search was running.
    Changed,
    /// A link to a file or folder. What it points to lies elsewhere and is
    /// not followed.
    Link,
    /// A folder that the rules leave out. It is reported once, without what is
    /// in it, so that a search can tell a folder it left out from one that
    /// does not exist.
    Excluded,
    /// A library of the Photos app of macOS, with all that is in it. Deleting
    /// a file inside would damage the library, so it is not searched.
    PhotoLibrary,
    /// It could not be read, for this reason.
    Unreadable(String),
}

/// Something that could not be compared: a file, or a folder with all that
/// is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unchecked {
    /// Like [`FileEntry::path`], as well as it can be shown.
    pub path: String,
    pub reason: Reason,
}

/// Names a file itself, whichever way leads to it. Two entries with the same
/// identity are one file and never two copies, even from two storages.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileIdentity(pub String);

/// What [`Storage::list`] comes across.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    File(FileEntry),
    Unchecked(Unchecked),
}

/// A file that is to be created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFile {
    /// Like [`FileEntry::path`]. Folders that are not there are created.
    pub path: String,
    /// When its original was last changed. The copy gets the same date.
    pub modified: Timestamp,
    /// Names the work, so that what is left of an attempt that was interrupted
    /// can be told from everything else. Consists of letters, digits and `-`.
    pub work: String,
}

/// The files of one [`Place`](crate::place::Place).
///
/// Dropping a future cancels the work. Work that blocks runs on a thread of
/// its own and has to notice that by itself.
pub trait Storage: Send + Sync {
    /// Whether deleted files usually go to a trash. Only a hint for what the
    /// user is told up front: [`Self::trash`] can still refuse a file.
    fn has_trash(&self) -> bool;

    /// Reports every file below the place, in any order. What cannot be read
    /// is reported as [`Found::Unchecked`] and the rest goes on. An error
    /// means that the list is not complete, so nothing may count as missing.
    fn list<'a>(&'a self, report: &'a (dyn Fn(Found) + Send + Sync)) -> BoxFuture<'a, Result<()>>;

    /// The checksum of the content, read now. Fails with
    /// [`Error::Changed`](crate::Error::Changed) if that is not the content
    /// `file` was found with.
    fn checksum<'a>(&'a self, file: &'a FileEntry, kind: ChecksumKind) -> BoxFuture<'a, Result<Checksum>>;

    /// Which file this is, whichever way led to it. It is only asked for files
    /// that seem to be copies, so it may open the file. An error means that it
    /// cannot be told, and then nothing is deleted.
    ///
    /// The default is right where [`FileEntry::id`] is the same for every way
    /// to a file.
    fn identity<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<FileIdentity>> {
        Box::pin(std::future::ready(Ok(FileIdentity(file.id.clone()))))
    }

    /// Whether the file belongs to somebody else who has shared it. Deleting
    /// it takes it from everybody, so the user is warned first.
    fn shared(&self, _file: &FileEntry) -> bool {
        false
    }

    /// Whether the file is still there as it was found:
    /// [`Error::Changed`](crate::Error::Changed) or
    /// [`Error::Gone`](crate::Error::Gone) if not. For the copy that stays,
    /// right before the other one goes.
    fn verify<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>>;

    /// A picture of the file for the user to look at. Never downloads the file
    /// itself: what is online makes its pictures there. Fails with
    /// [`Error::NoPicture`](crate::Error::NoPicture) if there is none.
    ///
    /// A [large](PictureSize::Large) one is of the file as it was found, or
    /// this fails like [`Self::verify`]. A small one can be of a later
    /// version, since asking for that would take too long in a list.
    fn picture<'a>(&'a self, file: &'a FileEntry, _size: PictureSize) -> BoxFuture<'a, Result<Picture>> {
        Box::pin(std::future::ready(Err(Error::NoPicture(file.path.clone()))))
    }

    /// Moves the file to the trash if it is unchanged. Never deletes it for
    /// good: where there is no trash for it, it stays and this fails with
    /// [`Error::NoTrash`](crate::Error::NoTrash).
    fn trash<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>>;

    /// Deletes the file for good if it is unchanged. Only for files that
    /// [`Self::trash`] refused and the user then agreed to lose.
    fn delete_forever<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>>;

    /// The content of the file, for a copy at another place. Fails with
    /// [`Error::Changed`](crate::Error::Changed) if the file is not as it was
    /// found, and with [`Error::NotWhole`](crate::Error::NotWhole) if the
    /// storage does not hand it out as a whole. What has to be downloaded for
    /// it is kept in `folder`, in a file that is gone with the content.
    fn content<'a>(&'a self, file: &'a FileEntry, folder: &'a Path) -> BoxFuture<'a, Result<Content>>;

    /// Creates a file with this content, and checks that it arrived. Until it
    /// is complete, nothing has its name.
    ///
    /// Never overwrites anything: if the name is taken, this fails with
    /// [`Error::Taken`](crate::Error::Taken). Only if the file there has the
    /// very same content, it counts as the new one, since an interrupted
    /// attempt may have created it.
    ///
    /// Dropping the future calls it off. The file can be there all the same,
    /// if that happens at the last moment.
    fn create<'a>(&'a self, new: &'a NewFile, content: &'a Content) -> BoxFuture<'a, Result<FileEntry>>;
}

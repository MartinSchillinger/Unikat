//! The files of a OneDrive folder.
//!
//! A file is known by its drive and its item in it, never by its path: a path
//! can mean another file by the time something is done with it. Its version
//! is the ETag, which changes with everything about the file, so one that was
//! only renamed or moved since the search is left alone too.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use futures_util::stream::{FuturesUnordered, StreamExt};
use jiff::Timestamp;
use reqwest::StatusCode;
use reqwest::header::{HeaderValue, IF_MATCH};
use serde::Deserialize;
use serde::de::IgnoredAny;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use url::Url;

use super::drive_key;
use super::session::{Later, Session};
use crate::names::Folders;
use crate::picture::{self, Picture, PictureSize};
use crate::quick_xor::QuickXor;
use crate::storage::local::on_thread;
use crate::storage::{
    Checksum, ChecksumKind, Content, FileEntry, FileIdentity, Found, NewFile, Reason, Storage, Unchecked,
};
use crate::{Error, Result, http};

/// What Unikat has to know about files and folders.
pub(super) const FIELDS: &str = "$select=id,name,size,eTag,file,folder,package,bundle,deleted,remoteItem,fileSystemInfo,\
                      lastModifiedDateTime,parentReference";

/// How many requests run at the same time. More of them only make OneDrive
/// ask for breaks.
const PARALLEL: usize = 4;

/// A folder in OneDrive with everything below it.
pub struct OneDriveStorage {
    pub(super) session: Arc<Session>,
    pub(super) folder: String,
    excluded: Folders,
    pub(super) shared: bool,
    /// Where the folders are that got new files, by path.
    pub(super) folders: tokio::sync::Mutex<HashMap<String, Location>>,
    /// The ids of the files that were created here.
    pub(super) made: Mutex<HashSet<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    id: Option<String>,
    name: Option<String>,
    size: Option<i64>,
    e_tag: Option<String>,
    file: Option<FileFacet>,
    folder: Option<IgnoredAny>,
    package: Option<IgnoredAny>,
    bundle: Option<IgnoredAny>,
    deleted: Option<IgnoredAny>,
    remote_item: Option<RemoteItem>,
    file_system_info: Option<FileSystemInfo>,
    last_modified_date_time: Option<Timestamp>,
    parent_reference: Option<ParentReference>,
}

#[derive(Debug, Deserialize)]
struct FileFacet {
    hashes: Option<Hashes>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hashes {
    quick_xor_hash: Option<String>,
}

/// What a shortcut points to.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteItem {
    id: Option<String>,
    parent_reference: Option<ParentReference>,
    folder: Option<IgnoredAny>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileSystemInfo {
    last_modified_date_time: Option<Timestamp>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParentReference {
    drive_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Page {
    value: Vec<Item>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<Url>,
}

/// Where a file or folder is, whatever its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Location {
    /// As [`drive_key`] writes it.
    pub(super) drive: String,
    item: String,
}

impl Location {
    fn new(drive: &str, item: &str) -> Self {
        Self { drive: drive_key(drive), item: item.to_owned() }
    }

    fn of(file: &FileEntry) -> Result<Self> {
        let (drive, item) = file.id.split_once('/').ok_or_else(|| Error::Gone(file.path.clone()))?;
        Ok(Self { drive: drive.to_owned(), item: item.to_owned() })
    }

    fn id(&self) -> String {
        format!("{}/{}", self.drive, self.item)
    }

    /// The same for every way to write the id. In private accounts, upper and
    /// lower case do not matter.
    fn key(&self) -> String {
        if self.drive.starts_with("b!") { self.id() } else { self.id().to_ascii_lowercase() }
    }

    pub(super) fn url(&self, session: &Session, more: &[&str], query: &str) -> Url {
        let mut path = vec!["drives", &self.drive, "items", &self.item];
        path.extend(more);
        session.url(&path, query)
    }

    /// The address of something in this folder, by its name.
    pub(super) fn child_url(&self, session: &Session, name: &str, more: &[&str], query: &str) -> Url {
        let item = format!("{}:", self.item);
        let name = if more.is_empty() { name.to_owned() } else { format!("{name}:") };
        let mut path = vec!["drives", &self.drive, "items", &item, &name];
        path.extend(more);
        session.url(&path, query)
    }

    fn children(&self, session: &Session) -> Url {
        self.url(session, &["children"], &format!("$top=1000&{FIELDS}"))
    }
}

/// The item at a path in the account's own OneDrive.
pub(super) async fn find(session: &Session, folder: &str) -> Result<Item> {
    let names: Vec<_> = folder.split('/').filter(|name| !name.is_empty()).collect();
    // These would lead to another folder than the one that was asked for.
    if names.iter().any(|name| matches!(*name, "." | "..")) {
        return Err(Error::Gone(folder.to_owned()));
    }
    let mut path = vec!["me", "drive", if names.is_empty() { "root" } else { "root:" }];
    path.extend(names);
    let answer = session.get(session.url(&path, FIELDS)).await?;
    if answer.status == StatusCode::NOT_FOUND { Err(Error::Gone(folder.to_owned())) } else { answer.json() }
}

/// See [`OneDrive::is_folder`](super::OneDrive::is_folder).
pub(super) async fn is_folder(session: &Session, path: &str) -> Result<bool> {
    Ok(find(session, path).await?.is_folder())
}

/// See [`OneDrive::folders`](super::OneDrive::folders).
pub(super) async fn folders(session: &Session, folder: &str) -> Result<Vec<String>> {
    let item = find(session, folder).await?;
    let location = item.location(&session.account().0).ok_or_else(|| Error::Gone(folder.to_owned()))?;
    let mut names = Vec::new();
    let mut next = Some(location.children(session));
    while let Some(url) = next {
        let page = page(session, session.get(url.clone()).await?.json()?, &url)?;
        names.extend(page.value.into_iter().filter(|item| item.is_folder()).filter_map(|item| item.name));
        next = page.next;
    }
    names.sort_by_cached_key(|name| crate::names::key(name));
    Ok(names)
}

/// Checks where the rest of a list is. The address comes from the server and
/// gets the token.
fn page(session: &Session, page: Page, url: &Url) -> Result<Page> {
    match &page.next {
        Some(next) if !session.is_graph(next) || next == url => {
            Err(Error::Refused("unexpected address for the rest of a list".into()))
        }
        _ => Ok(page),
    }
}

impl Item {
    pub(super) fn is_folder(&self) -> bool {
        self.folder.is_some() && self.remote_item.is_none() && self.bundle.is_none() && self.package.is_none()
    }

    pub(super) fn is_file(&self) -> bool {
        self.file.is_some() && self.remote_item.is_none() && self.package.is_none()
    }

    pub(super) fn has_size(&self, size: u64) -> bool {
        self.size.is_some_and(|own| u64::try_from(own) == Ok(size))
    }

    /// Where a shortcut leads, if this is one. The inner `None` is a shortcut
    /// that leads to no folder.
    #[allow(clippy::option_option)]
    pub(super) fn shortcut(&self) -> Option<Option<Location>> {
        self.remote_item.as_ref().map(|remote| remote.location().filter(|_| remote.folder.is_some()))
    }

    pub(super) fn location(&self, drive: &str) -> Option<Location> {
        let drive = self.parent_reference.as_ref().and_then(|parent| parent.drive_id.as_deref()).unwrap_or(drive);
        Some(Location::new(drive, self.id.as_deref()?))
    }

    /// The checksum, if OneDrive knows it.
    fn checksum(&self) -> Option<Checksum> {
        if self.size == Some(0) {
            return Some(Checksum::QuickXor(QuickXor::new().finish()));
        }
        let hash = self.file.as_ref()?.hashes.as_ref()?.quick_xor_hash.as_deref()?;
        STANDARD.decode(hash).ok()?.try_into().ok().map(Checksum::QuickXor)
    }

    /// The file as an entry, or why it is none.
    pub(super) fn entry(&self, location: &Location, path: String) -> std::result::Result<FileEntry, Reason> {
        let missing = |what| Reason::Unreadable(format!("OneDrive does not say its {what}"));
        let modified = self.file_system_info.as_ref().and_then(|info| info.last_modified_date_time);
        Ok(FileEntry {
            id: location.id(),
            path,
            checksum: Some(self.checksum().ok_or(Reason::NoChecksum)?),
            size: self.size.and_then(|size| size.try_into().ok()).ok_or_else(|| missing("size"))?,
            modified: modified.or(self.last_modified_date_time).ok_or_else(|| missing("date"))?,
            version: self.e_tag.clone().ok_or_else(|| missing("version"))?,
        })
    }
}

impl RemoteItem {
    fn location(&self) -> Option<Location> {
        let drive = self.parent_reference.as_ref()?.drive_id.as_deref()?;
        Some(Location::new(drive, self.id.as_deref()?))
    }
}

/// Whether a name can be used on every system. Others would lead somewhere
/// else as part of a path.
pub(super) fn is_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0'])
}

/// Something that has to be asked for during a search.
struct Request {
    /// Of the folder that is listed, or of the file.
    path: String,
    drive: String,
    url: Url,
    /// Whether this is one file and not a folder.
    single: bool,
}

/// A search through the folder.
struct Listing<'a> {
    storage: &'a OneDriveStorage,
    report: &'a (dyn Fn(Found) + Send + Sync),
    waiting: VecDeque<Request>,
    /// Files and folders that were found, by their keys. A shortcut can lead
    /// to a folder that is reached in another way too, and a file that is
    /// listed twice would be taken for its own copy.
    seen: HashSet<String>,
}

impl Listing<'_> {
    fn unchecked(&self, path: String, reason: Reason) {
        (self.report)(Found::Unchecked(Unchecked { path, reason }));
    }

    fn add_folder(&mut self, location: Location, path: String) {
        if self.seen.insert(location.key()) {
            let url = location.children(&self.storage.session);
            self.waiting.push_back(Request { path, drive: location.drive, url, single: false });
        }
    }

    fn add_file(&mut self, item: &Item, location: Location, path: String) {
        if self.seen.insert(location.key()) {
            match item.entry(&location, path.clone()) {
                Ok(file) => (self.report)(Found::File(file)),
                Err(reason) => self.unchecked(path, reason),
            }
        }
    }

    /// Follows a shortcut to something that somebody else has shared.
    fn add_shared(&mut self, remote: &RemoteItem, path: String) {
        if !self.storage.shared {
            return self.unchecked(path, Reason::Shared);
        }
        let Some(location) = remote.location() else {
            return self.unchecked(path, Reason::Unreadable("OneDrive does not say where it is".into()));
        };
        if remote.folder.is_some() {
            self.add_folder(location, path);
        } else {
            let url = location.url(&self.storage.session, &[], FIELDS);
            self.waiting.push_back(Request { path, drive: location.drive, url, single: true });
        }
    }

    fn add(&mut self, item: &Item, folder: &str, drive: &str) {
        let name = item.name.as_deref().unwrap_or_default();
        let path = if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
        if !is_name(name) {
            self.unchecked(path, Reason::Name);
        } else if item.deleted.is_some() {
            self.unchecked(path, Reason::Changed);
        } else if self.storage.excluded.contain(&path) {
            self.unchecked(path, Reason::Excluded);
        } else if let Some(remote) = &item.remote_item {
            self.add_shared(remote, path);
        } else if item.bundle.is_some() {
            // An album. Its pictures lie in folders.
            self.unchecked(path, Reason::Link);
        } else if let Some(location) = item.location(drive) {
            if item.is_folder() { self.add_folder(location, path) } else { self.add_file(item, location, path) }
        } else {
            self.unchecked(path, Reason::Unreadable("OneDrive does not say its id".into()));
        }
    }

    async fn run(mut self) -> Result<()> {
        let session = &self.storage.session;
        let mut running = FuturesUnordered::new();
        loop {
            while running.len() < PARALLEL
                && let Some(request) = self.waiting.pop_front()
            {
                running.push(async move { (session.get(request.url.clone()).await, request) });
            }
            let Some((answer, request)) = running.next().await else { return Ok(()) };
            // Without a connection the list is not complete.
            let answer = answer?;
            if answer.status == StatusCode::NOT_FOUND {
                self.unchecked(request.path, Reason::Changed);
            } else if !answer.status.is_success() {
                // Such as a folder that is locked. The others can be read.
                self.unchecked(request.path, Reason::Unreadable(answer.refusal()));
            } else if request.single {
                let item: Item = answer.json()?;
                match item.location(&request.drive) {
                    Some(location) => self.add_file(&item, location, request.path),
                    None => self.unchecked(request.path, Reason::Changed),
                }
            } else {
                let page = page(session, answer.json()?, &request.url)?;
                for item in &page.value {
                    self.add(item, &request.path, &request.drive);
                }
                if let Some(url) = page.next {
                    self.waiting.push_front(Request { url, ..request });
                }
            }
        }
    }
}

impl OneDriveStorage {
    pub(super) fn new(session: Arc<Session>, folder: &str, excluded: &[String], shared: bool) -> Self {
        Self {
            session,
            folder: folder.to_owned(),
            excluded: Folders::new(excluded),
            shared,
            folders: tokio::sync::Mutex::default(),
            made: Mutex::default(),
        }
    }

    /// The file as it is now. Fails if it is not as it was found.
    async fn unchanged(&self, file: &FileEntry) -> Result<Location> {
        self.unchanged_but(file, |now| now == file).await
    }

    /// The same if only this has to be true of the file.
    async fn unchanged_but(&self, file: &FileEntry, same: impl Fn(&FileEntry) -> bool) -> Result<Location> {
        let location = Location::of(file)?;
        let answer = self.session.get(location.url(&self.session, &[], FIELDS)).await?;
        if answer.status == StatusCode::NOT_FOUND {
            return Err(Error::Gone(file.path.clone()));
        }
        let item: Item = answer.json()?;
        if item.deleted.is_some() {
            return Err(Error::Gone(file.path.clone()));
        }
        match item.entry(&location, file.path.clone()) {
            Ok(now) if same(&now) => Ok(location),
            _ => Err(Error::Changed(file.path.clone())),
        }
    }

    /// A picture that OneDrive makes of the file.
    async fn thumbnail(&self, file: &FileEntry, size: PictureSize) -> Result<Picture> {
        let (location, sizes): (_, &[&str]) = match size {
            PictureSize::Small => (Location::of(file)?, &["medium"]),
            // OneDrive makes other sizes than its own on demand. Where it does
            // not, the largest of its own has 800 pixels.
            PictureSize::Large => (self.unchanged(file).await?, &["c1600x1600", "large"]),
        };
        for name in sizes {
            // This leads on to the picture, at an address that needs no token.
            let url = location.url(&self.session, &["thumbnails", "0", name, "content"], "");
            let answer = self.session.get(url).await?;
            if answer.status.is_success() {
                let picture = on_thread(move |_| Ok(picture::decode(&answer.body, size))).await?;
                return picture.ok_or_else(|| Error::NoPicture(file.path.clone()));
            }
            tracing::debug!(status = %answer.status, name, "OneDrive has no such picture");
            if answer.status == StatusCode::FORBIDDEN {
                return Err(Error::Refused(answer.refusal()));
            }
        }
        Err(Error::NoPicture(file.path.clone()))
    }

    /// Downloads the file and sums it up on the way. Nothing is kept, unless
    /// there is a file for it.
    async fn download(&self, file: &FileEntry, mut to: Option<&mut tokio::fs::File>) -> Result<Checksum> {
        let location = self.unchanged(file).await?;
        let url = location.url(&self.session, &["content"], "");
        let mut attempts = self.session.attempts();
        'attempts: loop {
            let mut response = match self.session.send(self.session.http().get(url.clone())).await? {
                Ok(response) => response,
                Err(later) => {
                    attempts.next(later).await?;
                    continue;
                }
            };
            if response.status() == StatusCode::NOT_FOUND {
                return Err(Error::Gone(file.path.clone()));
            } else if response.status() != StatusCode::OK {
                return Err(Error::Refused(format!("HTTP {}", response.status().as_u16())));
            }
            if let Some(to) = &mut to {
                to.rewind().await?;
                to.set_len(0).await?;
            }
            let (mut size, mut quick_xor, mut blake3) = (0, QuickXor::new(), blake3::Hasher::new());
            loop {
                match response.chunk().await {
                    Ok(Some(piece)) => {
                        size += piece.len() as u64;
                        quick_xor.update(&piece);
                        blake3.update(&piece);
                        if let Some(to) = &mut to {
                            to.write_all(&piece).await?;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let later = Later { error: http::offline(error), wait: None, maybe_done: true };
                        attempts.next(later).await?;
                        continue 'attempts;
                    }
                }
            }
            if let Some(to) = &mut to {
                to.flush().await?;
            }
            if size == file.size && Some(Checksum::QuickXor(quick_xor.finish())) == file.checksum {
                return Ok(Checksum::Blake3(blake3.finalize().into()));
            }
            // Either it was changed meanwhile, or OneDrive hands out
            // something else than it has.
            self.unchanged(file).await?;
            return Err(Error::NotWhole(file.path.clone()));
        }
    }
}

impl Storage for OneDriveStorage {
    fn has_trash(&self) -> bool {
        true
    }

    fn list<'a>(&'a self, report: &'a (dyn Fn(Found) + Send + Sync)) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let top = find(&self.session, &self.folder).await?;
            let mut listing = Listing { storage: self, report, waiting: VecDeque::new(), seen: HashSet::new() };
            if let Some(remote) = &top.remote_item {
                listing.add_shared(remote, String::new());
            } else {
                let location = top.location(&self.session.account().0).filter(|_| top.is_folder());
                listing.add_folder(location.ok_or_else(|| Error::Gone(self.folder.clone()))?, String::new());
            }
            listing.run().await
        })
    }

    fn checksum<'a>(&'a self, file: &'a FileEntry, kind: ChecksumKind) -> BoxFuture<'a, Result<Checksum>> {
        Box::pin(async move {
            match kind {
                ChecksumKind::QuickXor => {
                    self.unchanged(file).await?;
                    file.checksum.ok_or_else(|| Error::Changed(file.path.clone()))
                }
                ChecksumKind::Blake3 => self.download(file, None).await,
            }
        })
    }

    fn identity<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<FileIdentity>> {
        Box::pin(async move { Ok(FileIdentity(Location::of(file)?.key())) })
    }

    fn shared(&self, file: &FileEntry) -> bool {
        // If it cannot be told, the warning is the careful answer.
        Location::of(file).map_or(true, |location| location.drive != self.session.account().0)
    }

    fn verify<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // OneDrive goes on working on a new file for a while, which changes
            // its version but not its content.
            let is_new = self.made.lock().unwrap_or_else(PoisonError::into_inner).contains(&file.id);
            let same =
                |now: &FileEntry| now == file || is_new && (now.size, now.checksum) == (file.size, file.checksum);
            self.unchanged_but(file, same).await.map(|_| ())
        })
    }

    fn picture<'a>(&'a self, file: &'a FileEntry, size: PictureSize) -> BoxFuture<'a, Result<Picture>> {
        Box::pin(self.thumbnail(file, size))
    }

    fn trash<'a>(&'a self, file: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // OneDrive compares the version itself right when it deletes.
            let version = HeaderValue::from_str(&file.version).map_err(|_| Error::Changed(file.path.clone()))?;
            let mut attempts = self.session.attempts();
            let mut maybe_done = false;
            loop {
                let location = match self.unchanged(file).await {
                    // An attempt before this one did it, only the answer got lost.
                    Err(Error::Gone(_)) if maybe_done => return Ok(()),
                    result => result?,
                };
                let request = self.session.http().delete(location.url(&self.session, &[], ""));
                let response = match self.session.send(request.header(IF_MATCH, &version)).await? {
                    Ok(response) => response,
                    Err(later) => {
                        maybe_done |= later.maybe_done;
                        attempts.next(later).await?;
                        continue;
                    }
                };
                return match response.status() {
                    status if status.is_success() => Ok(()),
                    StatusCode::PRECONDITION_FAILED => Err(Error::Changed(file.path.clone())),
                    StatusCode::NOT_FOUND if maybe_done => Ok(()),
                    StatusCode::NOT_FOUND => Err(Error::Gone(file.path.clone())),
                    status => {
                        let body = http::read(response).await.unwrap_or_default(); // only for the error text
                        Err(Error::Refused(super::session::Answer { status, body }.refusal()))
                    }
                };
            }
        })
    }

    /// OneDrive has a trash for every file, so there is never a reason. Its
    /// request for deleting for good also cannot check the version.
    fn delete_forever<'a>(&'a self, _: &'a FileEntry) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(Error::Refused("files in OneDrive only go to its trash".into())) })
    }

    fn content<'a>(&'a self, file: &'a FileEntry, folder: &'a Path) -> BoxFuture<'a, Result<Content>> {
        Box::pin(async move {
            let folder = folder.to_owned();
            let kept = on_thread(move |_| Ok(tempfile::tempfile_in(folder)?)).await?;
            let mut kept = tokio::fs::File::from_std(kept);
            let whole = self.download(file, Some(&mut kept)).await.map_err(|error| match error {
                Error::Io(error) if error.kind() == ErrorKind::StorageFull => Error::Full(file.path.clone()),
                error => error,
            })?;
            let content = Content::new(kept.into_std().await, file.size, |_| Ok(()));
            // This computer can fail, too.
            let read = content.clone();
            if on_thread(move |stop| read.sums(stop)).await?.get(ChecksumKind::Blake3) != whole {
                return Err(io::Error::new(ErrorKind::InvalidData, "the download was not kept properly").into());
            }
            Ok(content)
        })
    }

    fn create<'a>(&'a self, new: &'a NewFile, content: &'a Content) -> BoxFuture<'a, Result<FileEntry>> {
        Box::pin(self.upload(new, content))
    }
}

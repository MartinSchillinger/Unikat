//! Creates files in OneDrive.
//!
//! A file goes there in pieces, in an upload session. Its name appears only
//! once all of it has arrived, and OneDrive refuses it if another file has the
//! name by then. A piece that got lost is sent again, and if the last answer
//! got lost, the file is found by its name and its checksum.

use std::sync::Arc;

use reqwest::StatusCode;
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, IF_MATCH};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use super::files::{FIELDS, Item, Location, OneDriveStorage, find, is_name};
use super::session::{Answer, Later, Session};
use crate::storage::local::on_thread;
use crate::storage::{ChecksumKind, Content, FileEntry, NewFile, Reader, Reason, Sums};
use crate::{Error, Result, http, names};

/// How much is sent at once. OneDrive demands a multiple of 320 KiB, and
/// recommends 5 to 10 MiB.
const PIECE: usize = 16 * 320 * 1024;

/// An upload that has begun. Dropping it before it is complete throws away
/// what has arrived.
struct Upload {
    session: Arc<Session>,
    /// It is a key by itself, so it must not get into a log or an error.
    url: Url,
    complete: bool,
}

impl Drop for Upload {
    fn drop(&mut self) {
        if self.complete {
            return;
        }
        // If it does not get through, OneDrive throws it away after some days.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let (session, url) = (self.session.clone(), self.url.clone());
            runtime.spawn(async move {
                let _ = session.send_open(session.uploads().delete(url), Arc::default()).await;
            });
        }
    }
}

/// What came of sending a piece.
enum Sent {
    /// It arrived, and more is expected.
    More,
    /// It was the last one, and the file is there.
    Complete(Box<Item>),
    /// The upload has to start over, for this reason. The file can be there.
    Lost(Error),
}

/// One piece of the content, with the reader for the next one.
struct Piece {
    bytes: Vec<u8>,
    rest: Result<Reader, Sums>,
}

/// Reads the next piece. With the last one come the checksums, but only if
/// the content is what was meant.
async fn next_piece(mut reader: Reader, left: u64) -> Result<Piece> {
    on_thread(move |_| {
        let mut bytes = vec![0; usize::try_from(left).unwrap_or(PIECE).min(PIECE)];
        let read = reader.read(&mut bytes)?;
        bytes.truncate(read);
        let is_last = read as u64 == left || read == 0;
        Ok(Piece { bytes, rest: if is_last { Err(reader.finish()?) } else { Ok(reader) } })
    })
    .await
}

fn json(body: &Value) -> Vec<u8> {
    serde_json::to_vec(body).expect("it is a value already")
}

/// The error for an answer that is no success.
fn refused(answer: &Answer, path: &str) -> Error {
    if answer.status == StatusCode::INSUFFICIENT_STORAGE || answer.refusal().contains("quotaLimitReached") {
        Error::Full(path.to_owned())
    } else {
        Error::Refused(answer.refusal())
    }
}

impl OneDriveStorage {
    /// See [`Storage::create`](crate::storage::Storage::create).
    pub(super) async fn upload(&self, new: &NewFile, content: &Content) -> Result<FileEntry> {
        let name = names::name(&new.path);
        if !is_name(name) {
            return Err(Error::Refused("OneDrive takes no such name".into()));
        }
        let mut attempts = self.session.attempts();
        loop {
            let folder = self.folder_for(names::parent(&new.path)).await?;
            if let Some(item) = self.child(&folder, name).await? {
                return self.look_at_taken(item, &folder, new, content).await;
            }
            match self.try_upload(&folder, name, new, content).await? {
                Ok((item, sums)) => return self.settle(item, &folder, new, sums).await,
                // Somebody may have deleted the folder, or the file is there.
                Err(error) => {
                    self.folders.lock().await.clear();
                    attempts.next(Later { error, wait: None, maybe_done: true }).await?;
                }
            }
        }
    }

    /// Sends the whole content once. The inner error means that this has to
    /// be tried again.
    async fn try_upload(
        &self,
        folder: &Location,
        name: &str,
        new: &NewFile,
        content: &Content,
    ) -> Result<Result<(Item, Sums)>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Started {
            upload_url: Url,
        }
        let body = json(&json!({"item": {
            "@microsoft.graph.conflictBehavior": "fail",
            "name": name,
            "fileSystemInfo": {"lastModifiedDateTime": new.modified},
        }}));
        let url = folder.child_url(&self.session, name, &["createUploadSession"], "");
        let answer = self.post(url, body).await?;
        match answer.status {
            StatusCode::CONFLICT | StatusCode::NOT_FOUND => return Ok(Err(refused(&answer, &new.path))),
            status if !status.is_success() => return Err(refused(&answer, &new.path)),
            _ => {}
        }
        let Started { upload_url: url } = answer.json()?;
        if !http::is_secure(&url) {
            return Err(Error::Refused("the address for the upload is not encrypted".into()));
        }
        let mut upload = Upload { session: self.session.clone(), url, complete: false };
        let (mut reader, size) = (content.reader()?, content.size());
        let mut start = 0;
        loop {
            let Piece { bytes, rest } = next_piece(reader, size - start).await?;
            let length = bytes.len() as u64;
            match (self.send_piece(&upload, Arc::new(bytes), start, size, &new.path).await?, rest) {
                (Sent::More, Ok(next)) => (reader, start) = (next, start + length),
                (Sent::Complete(item), Err(sums)) => {
                    upload.complete = true;
                    return Ok(Ok((*item, sums)));
                }
                (Sent::Lost(error), _) => return Ok(Err(error)),
                (Sent::More | Sent::Complete(_), _) => {
                    return Ok(Err(Error::Refused("OneDrive expects a file of another size".into())));
                }
            }
        }
    }

    async fn send_piece(
        &self,
        upload: &Upload,
        bytes: Arc<Vec<u8>>,
        start: u64,
        size: u64,
        path: &str,
    ) -> Result<Sent> {
        let end = start + bytes.len() as u64;
        let mut attempts = self.session.attempts();
        loop {
            let request = self.session.uploads().put(upload.url.clone());
            let request = request.header(CONTENT_RANGE, format!("bytes {start}-{}/{size}", end - 1));
            let later = match self.session.send_open(request, bytes.clone()).await {
                Ok(answer) => match answer.status {
                    StatusCode::ACCEPTED if end < size => return Ok(Sent::More),
                    StatusCode::OK | StatusCode::CREATED => return Ok(Sent::Complete(answer.json()?)),
                    // OneDrive has the piece already, or expects another one.
                    StatusCode::RANGE_NOT_SATISFIABLE | StatusCode::ACCEPTED => {
                        Later { error: refused(&answer, path), wait: None, maybe_done: true }
                    }
                    StatusCode::NOT_FOUND | StatusCode::CONFLICT => return Ok(Sent::Lost(refused(&answer, path))),
                    _ => return Err(refused(&answer, path)),
                },
                Err(later) => later,
            };
            attempts.next(later).await?;
            match self.expected(upload).await? {
                Some(next) if next == start => {}
                Some(next) if next == end && end < size => return Ok(Sent::More),
                // It is complete, or was thrown away.
                _ => return Ok(Sent::Lost(Error::Offline("the upload was interrupted".into()))),
            }
        }
    }

    /// The position of the byte that OneDrive wants next. `None` if it does not
    /// know the upload any more.
    async fn expected(&self, upload: &Upload) -> Result<Option<u64>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Status {
            next_expected_ranges: Vec<String>,
        }
        let mut attempts = self.session.attempts();
        loop {
            let request = self.session.uploads().get(upload.url.clone());
            match self.session.send_open(request, Arc::default()).await {
                Ok(answer) if answer.status.is_success() => {
                    let ranges = answer.json::<Status>()?.next_expected_ranges;
                    return Ok(ranges.first().and_then(|range| range.split('-').next()?.parse().ok()));
                }
                Ok(_) => return Ok(None),
                Err(later) => attempts.next(later).await?,
            }
        }
    }

    /// Whether the file that has the name already has the same content.
    async fn look_at_taken(
        &self,
        item: Item,
        folder: &Location,
        new: &NewFile,
        content: &Content,
    ) -> Result<FileEntry> {
        let taken = || Error::Taken(new.path.clone());
        if !item.is_file() || !item.has_size(content.size()) {
            return Err(taken());
        }
        let content = content.clone();
        let sums = on_thread(move |stop| content.sums(stop)).await?;
        let location = item.location(&folder.drive).ok_or_else(taken)?;
        match self.with_checksum(item, &location, &new.path).await {
            Ok(entry) if entry.checksum == Some(sums.get(ChecksumKind::QuickXor)) => Ok(self.made(entry)),
            Ok(_) | Err(Error::Altered(_)) => Err(taken()),
            Err(error) => Err(error),
        }
    }

    /// Checks what OneDrive made of the file, and that it has the right date.
    async fn settle(&self, item: Item, folder: &Location, new: &NewFile, sums: Sums) -> Result<FileEntry> {
        let location =
            item.location(&folder.drive).ok_or_else(|| Error::Refused("OneDrive does not say its id".into()))?;
        let mut entry = self.with_checksum(item, &location, &new.path).await?;
        if entry.checksum != Some(sums.get(ChecksumKind::QuickXor)) {
            return Err(Error::Altered(new.path.clone()));
        }
        // OneDrive may keep whole seconds only.
        if (entry.modified.as_second() - new.modified.as_second()).abs() > 1 {
            let body = json(&json!({"fileSystemInfo": {"lastModifiedDateTime": new.modified}}));
            let mut attempts = self.session.attempts();
            let answer = loop {
                let request = self.session.http().patch(location.url(&self.session, &[], FIELDS));
                let request = request.header(CONTENT_TYPE, "application/json").header(IF_MATCH, &entry.version);
                match self.session.answer(request.body(body.clone())).await? {
                    Ok(answer) => break answer,
                    Err(later) => attempts.next(later).await?,
                }
                // The attempt can have changed the version.
                let item: Item = self.session.get(location.url(&self.session, &[], FIELDS)).await?.json()?;
                entry = self.with_checksum(item, &location, &new.path).await?;
            };
            entry = self.with_checksum(answer.json()?, &location, &new.path).await?;
        }
        Ok(self.made(entry))
    }

    /// The new file as an entry. OneDrive can take a while for the checksum.
    async fn with_checksum(&self, mut item: Item, location: &Location, path: &str) -> Result<FileEntry> {
        let mut attempts = self.session.attempts();
        loop {
            match item.entry(location, path.to_owned()) {
                Ok(entry) => return Ok(entry),
                Err(Reason::NoChecksum) => {
                    let later = Later { error: Error::Altered(path.to_owned()), wait: None, maybe_done: true };
                    attempts.next(later).await?;
                }
                Err(_) => return Err(Error::Altered(path.to_owned())),
            }
            item = self.session.get(location.url(&self.session, &[], FIELDS)).await?.json()?;
        }
    }

    fn made(&self, entry: FileEntry) -> FileEntry {
        self.made.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(entry.id.clone());
        entry
    }

    /// The folder for a new file, which is created if it is not there.
    async fn folder_for(&self, path: &str) -> Result<Location> {
        // Held meanwhile, so that no folder is created twice.
        let mut known = self.folders.lock().await;
        let mut path_so_far = String::new();
        let mut folder = match known.get("") {
            Some(top) => top.clone(),
            None => {
                let top = find(&self.session, &self.folder).await?;
                self.lead_to(&top, &self.session.account().0, &self.folder)?
            }
        };
        known.insert(String::new(), folder.clone());
        for name in path.split('/').filter(|name| !name.is_empty()) {
            path_so_far = names::join(&path_so_far, name);
            folder = match known.get(&path_so_far) {
                Some(next) => next.clone(),
                None => self.folder_in(&folder, name, &path_so_far).await?,
            };
            known.insert(path_so_far.clone(), folder.clone());
        }
        Ok(folder)
    }

    /// The folder with this name in another one. It is created if it is not
    /// there.
    async fn folder_in(&self, folder: &Location, name: &str, path: &str) -> Result<Location> {
        if !is_name(name) {
            return Err(Error::Refused("OneDrive takes no such name".into()));
        }
        let body = json(&json!({"name": name, "folder": {}, "@microsoft.graph.conflictBehavior": "fail"}));
        let mut attempts = self.session.attempts();
        loop {
            if let Some(item) = self.child(folder, name).await? {
                return self.lead_to(&item, &folder.drive, path);
            }
            let answer = self.post(folder.url(&self.session, &["children"], ""), body.clone()).await?;
            match answer.status {
                // Somebody was faster, or the first answer got lost.
                StatusCode::CONFLICT => {
                    let error = refused(&answer, path);
                    attempts.next(Later { error, wait: None, maybe_done: true }).await?;
                }
                status if status.is_success() => return self.lead_to(&answer.json()?, &folder.drive, path),
                _ => return Err(refused(&answer, path)),
            }
        }
    }

    /// Where a folder is, also behind a shortcut to one of somebody else.
    fn lead_to(&self, item: &Item, drive: &str, path: &str) -> Result<Location> {
        let location = match item.shortcut() {
            Some(_) if !self.shared => None,
            Some(location) => location,
            None => item.location(drive).filter(|_| item.is_folder()),
        };
        location.ok_or_else(|| Error::Refused(format!("{path} is no folder of this account")))
    }

    async fn child(&self, folder: &Location, name: &str) -> Result<Option<Item>> {
        let answer = self.session.get(folder.child_url(&self.session, name, &[], FIELDS)).await?;
        if answer.status == StatusCode::NOT_FOUND { Ok(None) } else { answer.json().map(Some) }
    }

    /// Asks for something that can be asked for twice.
    async fn post(&self, url: Url, body: Vec<u8>) -> Result<Answer> {
        let mut attempts = self.session.attempts();
        loop {
            let request = self.session.http().post(url.clone()).header(CONTENT_TYPE, "application/json");
            match self.session.answer(request.body(body.clone())).await? {
                Ok(answer) => return Ok(answer),
                Err(later) => attempts.next(later).await?,
            }
        }
    }
}

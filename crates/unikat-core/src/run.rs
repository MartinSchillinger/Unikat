//! Does what a [`Plan`] lists.
//!
//! A [`Run`] goes through the files one by one. Before it deletes one, it
//! checks that a copy that stays is still there, unchanged, and really another
//! file. Whatever is not as it was found is left alone, with the reason
//! ([`Why`]).
//!
//! What is about to happen is in the [`log`] before it happens. So after a
//! crash it is clear what was done, and [`Run::resume`] goes on with the
//! rest. If the log cannot be written, nothing more is done.
//!
//! Files go to the trash. One that has none stays ([`Why::NoTrash`]) unless
//! the user agreed to lose exactly this file, see [`Run::work`].
//!
//! Copies never overwrite anything. Moving is copying, checking the copy, and
//! then deleting the original like any other file that has a copy.

pub mod log;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::StreamExt;
use futures_util::stream;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use tokio::sync::watch;

use crate::compare::{Kind, Located, Plan, Search, Step, Total, Transfer};
use crate::names;
use crate::place::{Overlap, Place, Scope, Side, SyncedFolder, overlap, resolved_synced};
use crate::rules::RuleSet;
use crate::storage::local::on_thread;
use crate::storage::{FileEntry, NewFile, Storage};
use crate::{Error, Result};
use log::{Event, Head, Log};

/// How many files of a OneDrive account go at the same time. Each one takes
/// several requests, and most of the time is spent waiting.
const AT_ONCE_ONLINE: usize = 4;

/// How many names are tried for a copy.
const NAMES: usize = 1000;

/// The two ways a file can go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Trash,
    Forever,
}

/// Why something was not done with a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// It is another file than the one that was found.
    Changed,
    /// It was not there any more.
    Gone,
    /// None of the copies that were to stay is there as it was found.
    NoCopy,
    /// It turned out to be the very file that was to stay.
    SameFile,
    /// The trash does not take it, and the user did not agree to lose it.
    NoTrash,
    /// OneDrive hands it out without a part of it, so a copy would lack that.
    /// That is so for the videos of Live Photos.
    NotWhole,
    /// The other place changed the copy when it took it in. It is at this
    /// path, but it is not the same.
    Altered(String),
    /// It did not work, for this reason.
    Failed(String),
}

/// What became of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It went this way.
    Deleted(Way),
    /// Unikat was interrupted while it deleted the file this way, and later the
    /// file was gone. So it most likely went this way.
    Presumed(Way),
    /// This is its copy on the other side.
    Copied(FileEntry),
    /// This is its copy on the other side, and the original went this way.
    Moved { copy: FileEntry, way: Way },
    /// It was to be moved. This is its copy, but the original had to stay.
    Stayed { copy: FileEntry, why: Why },
    /// Nothing was done.
    Left(Why),
}

/// How far a file is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum State {
    /// Its turn has not come.
    #[default]
    Open,
    /// It is being deleted. In a run that does not work any more, nobody knows
    /// whether that was done.
    Begun(Way),
    /// It is being copied. In a run that does not work any more, the copy can
    /// be there.
    Copying,
    /// It was copied, and the original is to go.
    Copied(FileEntry),
    /// It was copied, and the original is being deleted, as with
    /// [`Self::Begun`].
    Removing {
        copy: FileEntry,
        way: Way,
    },
    Done(Outcome),
}

impl State {
    /// The copy on the other side, as soon as it is there.
    pub fn copy(&self) -> Option<&FileEntry> {
        match self {
            State::Copied(copy)
            | State::Removing { copy, .. }
            | State::Done(Outcome::Copied(copy) | Outcome::Moved { copy, .. } | Outcome::Stayed { copy, .. }) => {
                Some(copy)
            }
            _ => None,
        }
    }

    /// Whether everything that was planned for the file was done.
    pub fn is_done(&self) -> bool {
        match self {
            State::Done(Outcome::Left(_) | Outcome::Stayed { .. }) => false,
            State::Done(_) => true,
            _ => false,
        }
    }

    /// Which way the file went, if it is gone.
    pub fn went(&self) -> Option<Way> {
        match self {
            State::Done(Outcome::Deleted(way) | Outcome::Presumed(way) | Outcome::Moved { way, .. }) => Some(*way),
            _ => None,
        }
    }

    /// Whether the file stays only because the trash does not take it.
    pub fn has_no_trash(&self) -> bool {
        matches!(self, State::Done(Outcome::Left(Why::NoTrash) | Outcome::Stayed { why: Why::NoTrash, .. }))
    }
}

/// What came of a run so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Summary {
    pub trashed: Total,
    pub forever: Total,
    #[serde(default)]
    pub copied: Total,
    #[serde(default)]
    pub moved: Total,
    /// Copied, although they were to be moved.
    #[serde(default)]
    pub stayed: Total,
    pub left: Total,
    /// What is still to be done.
    pub open: Total,
}

impl Summary {
    /// How many files something did not work with.
    pub fn failed(&self) -> usize {
        self.stayed.files + self.left.files
    }

    pub(crate) fn of(steps: &[Step], states: &[State]) -> Self {
        let mut summary = Self::default();
        for (step, state) in steps.iter().zip(states) {
            let total = match state {
                State::Open | State::Begun(_) | State::Copying | State::Copied(_) | State::Removing { .. } => {
                    &mut summary.open
                }
                State::Done(Outcome::Deleted(Way::Trash) | Outcome::Presumed(Way::Trash)) => &mut summary.trashed,
                State::Done(Outcome::Deleted(Way::Forever) | Outcome::Presumed(Way::Forever)) => &mut summary.forever,
                State::Done(Outcome::Copied(_)) => &mut summary.copied,
                State::Done(Outcome::Moved { .. }) => &mut summary.moved,
                State::Done(Outcome::Stayed { .. }) => &mut summary.stayed,
                State::Done(Outcome::Left(_)) => &mut summary.left,
            };
            *total += Total { files: 1, bytes: step.file().entry.size };
        }
        summary
    }
}

/// A list of what is to be done, and what became of each file.
pub struct Run {
    head: Head,
    steps: Vec<Step>,
    states: Mutex<Vec<State>>,
    /// By side, source first. `None` where nothing is to be done.
    storages: [Option<Arc<dyn Storage>>; 2],
    log: Arc<Log>,
    stop: watch::Sender<bool>,
    /// The trash of this computer is not made for several files at once.
    trash: tokio::sync::Mutex<()>,
}

/// Called with the position of each file whose [`State`] changed. The run
/// waits for it, so it must not block.
pub type Report<'a> = &'a (dyn Fn(usize) + Send + Sync);

impl Run {
    /// Prepares a run for what `search` found, and starts its log in `folder`.
    /// Changes nothing yet.
    pub async fn new(search: &Search, scope: Scope, rules: RuleSet, plan: &Plan, folder: PathBuf) -> Result<Self> {
        let steps = plan.steps();
        let storages = Side::BOTH.map(|side| search.storage(side).filter(|_| concerns(&steps, side)).cloned());
        let head = Head { started: Timestamp::now(), scope, rules, steps: steps.len() };
        let (log, steps, head) = on_thread(move |_| Ok((Log::create(&folder, &head, &steps)?, steps, head))).await?;
        Ok(Self {
            head,
            states: Mutex::new(vec![State::Open; steps.len()]),
            steps,
            storages,
            log: Arc::new(log),
            stop: watch::Sender::new(false),
            trash: tokio::sync::Mutex::default(),
        })
    }

    /// Prepares to go on with a run that ended early. `open` and `synced` are
    /// the same as for [`Search::new`]. Fails if the places are the same files
    /// by now.
    pub async fn resume<F: Future<Output = Result<Arc<dyn Storage>>>>(
        path: PathBuf,
        synced: &[SyncedFolder],
        mut open: impl FnMut(Place) -> F,
    ) -> Result<Self> {
        let (log, logged) = on_thread(move |_| {
            let log = Log::open(&path)?;
            Ok((log, log::read(&path)?))
        })
        .await?;
        let mut storages = [None, None];
        for (storage, side) in storages.iter_mut().zip(Side::BOTH) {
            if concerns(&logged.steps, side) {
                let place = place_of(&logged.head.scope, side)
                    .ok_or_else(|| Error::Internal("the log names a place that was not searched".into()))?;
                *storage = Some(open(place.resolved().await?).await?);
            }
        }
        if let Scope::Two { source, target } = &logged.head.scope {
            let (source, target) = (source.resolved().await?, target.resolved().await?);
            if overlap(&source, &target, &resolved_synced(synced).await?) == Some(Overlap::Synced) {
                return Err(Error::Synced);
            }
        }
        Ok(Self {
            head: logged.head,
            steps: logged.steps,
            states: Mutex::new(logged.states),
            storages,
            log: Arc::new(log),
            stop: watch::Sender::new(false),
            trash: tokio::sync::Mutex::default(),
        })
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    /// What is to be done, in the order of the plan.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// How far each file is.
    pub fn states(&self) -> Vec<State> {
        self.lock().clone()
    }

    pub fn summary(&self) -> Summary {
        Summary::of(&self.steps, &self.lock())
    }

    /// What its log says after it ended, without reading it.
    pub fn logged(&self) -> log::Logged {
        log::Logged {
            path: self.path().to_owned(),
            head: self.head.clone(),
            steps: self.steps.clone(),
            states: self.states(),
            ended: Some(Timestamp::now()),
            error: None,
        }
    }

    /// Where the log is.
    pub fn path(&self) -> &Path {
        self.log.path()
    }

    /// Whether this storage says that it has a trash, see
    /// [`Storage::has_trash`].
    pub fn has_trash(&self, side: Side) -> bool {
        self.storages[index(side)].as_ref().is_some_and(|storage| storage.has_trash())
    }

    /// Lets [`Self::work`] end once the files it is at are done. Copies that
    /// are under way are called off, since a large one can take long.
    pub fn stop(&self) {
        self.stop.send_replace(true);
    }

    /// Does what is still to be done. Files that the trash refuses go for good
    /// if they are in `agreed`, by position in [`Self::steps`]: the user was
    /// told about exactly these. That also goes for files that an earlier call
    /// left with [`Why::NoTrash`].
    ///
    /// Ends early after [`Self::stop`], and with an error if going on makes no
    /// sense, such as without a connection. It can be called again for the
    /// rest.
    ///
    /// Do not drop the future to stop it: then it is not clear what became of
    /// the files it was at.
    pub async fn work(&self, agreed: HashSet<usize>, report: Report<'_>) -> Result<()> {
        self.stop.send_replace(false);
        let locked = self.write(move |log| log.lock()).await;
        let mut result = match locked {
            Ok(()) if !agreed.is_empty() => {
                let mut files: Vec<_> = agreed.iter().copied().collect();
                files.sort_unstable();
                self.write(move |log| log.write(&Event::Agreed { files }, true)).await
            }
            locked => locked,
        };
        for transfers in [false, true] {
            for side in Side::BOTH {
                if result.is_ok() {
                    result = self.work_on(side, transfers, &agreed, report).await;
                }
            }
        }
        let rest = Event::Rest {
            at: Timestamp::now(),
            summary: self.summary(),
            error: result.as_ref().err().map(|error| error.to_string()),
        };
        let closed = self.write(move |log| log.write(&rest, true).and_then(|()| log.unlock())).await;
        result.and(closed)
    }

    /// Goes through the deletions or the transfers of the files on this side.
    async fn work_on(&self, side: Side, transfers: bool, agreed: &HashSet<usize>, report: Report<'_>) -> Result<()> {
        let states = self.states();
        let todo = states.into_iter().enumerate().filter(|(i, state)| {
            let step = &self.steps[*i];
            step.file().side == side
                && step.transfer().is_some() == transfers
                && match state {
                    State::Done(_) => state.has_no_trash() && agreed.contains(i),
                    _ => true,
                }
        });
        let is_online = |side| self.is_online(side);
        let at_once = if is_online(side) || transfers && is_online(side.other()) { AT_ONCE_ONLINE } else { 1 };
        let failed = Mutex::new(None);
        stream::iter(todo)
            .take_while(|_| std::future::ready(!*self.stop.borrow()))
            .map(|(i, before)| {
                let failed = &failed;
                async move {
                    if let Err(error) = self.step(i, before, agreed.contains(&i), report).await {
                        // The files that are under way still come to their end.
                        self.stop();
                        failed.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(error);
                    }
                }
            })
            .buffer_unordered(at_once)
            .collect::<()>()
            .await;
        failed.into_inner().unwrap_or_else(PoisonError::into_inner).map_or(Ok(()), Err)
    }

    /// Does one thing, or finds out why not. An error ends the run.
    async fn step(&self, i: usize, before: State, agreed: bool, report: Report<'_>) -> Result<()> {
        let outcome = match &self.steps[i] {
            Step::Delete(deletion) => {
                let (file, stays) = (&deletion.file, &deletion.stays);
                if let State::Begun(way) = before
                    && self.is_gone(file).await?
                {
                    Outcome::Presumed(way)
                } else {
                    self.delete(i, file, stays, agreed, report).await?.map_or_else(Outcome::Left, Outcome::Deleted)
                }
            }
            Step::Transfer(transfer) => match self.transfer(i, transfer, before, agreed, report).await? {
                Some(outcome) => outcome,
                None => return self.note(Event::CalledOff { file: i }, false, report).await,
            },
        };
        // This line can wait to reach the disk with the next one. If it is
        // lost, the file is one of those that nobody knows about.
        self.note(Event::End { file: i, outcome }, false, report).await
    }

    /// `None` if it was called off before the copy was there.
    async fn transfer(
        &self,
        i: usize,
        transfer: &Transfer,
        before: State,
        agreed: bool,
        report: Report<'_>,
    ) -> Result<Option<Outcome>> {
        let file = &transfer.file;
        let there = file.side.other();
        if let State::Removing { copy, way } = &before
            && self.is_gone(file).await?
        {
            return Ok(Some(Outcome::Moved { copy: copy.clone(), way: *way }));
        }
        let copy = match before.copy() {
            // The copy may be gone since, or OneDrive worked on it.
            Some(copy) if self.storage(there)?.verify(copy).await.is_ok() => copy.clone(),
            _ => {
                self.note(Event::Copy { file: i }, true, report).await?;
                let mut stop = self.stop.subscribe();
                let copied = tokio::select! {
                    copied = self.copy(i, transfer) => copied,
                    _ = stop.wait_for(|stop| *stop) => return Ok(None),
                };
                match copied {
                    Ok(copy) => copy,
                    Err(error) => {
                        let why = self.why(file.side, error).await?;
                        self.check_place(there).await?;
                        return Ok(Some(Outcome::Left(why)));
                    }
                }
            }
        };
        if transfer.kind == Kind::Copy {
            return Ok(Some(Outcome::Copied(copy)));
        }
        self.note(Event::Copied { file: i, copy: copy.clone() }, true, report).await?;
        let stays = [Located { side: there, entry: copy.clone() }];
        Ok(Some(match self.delete(i, file, &stays, agreed, report).await? {
            Ok(way) => Outcome::Moved { copy, way },
            Err(why) => Outcome::Stayed { copy, why },
        }))
    }

    /// Copies a file to the first name that is free.
    async fn copy(&self, i: usize, transfer: &Transfer) -> Result<FileEntry> {
        let file = &transfer.file;
        // What is downloaded in between lies next to the log, so not in a
        // temporary folder that can be small.
        let folder = self.path().parent().ok_or_else(|| Error::Internal("the log is in no folder".into()))?;
        let content = self.storage(file.side)?.content(&file.entry, folder).await?;
        let log = self.path().file_stem().unwrap_or_default().to_string_lossy();
        let wanted = names::join(names::parent(&transfer.to), file.entry.name());
        let others = (2..NAMES).map(|number| names::numbered(&wanted, number)).filter(|path| *path != transfer.to);
        for path in std::iter::once(transfer.to.clone()).chain(others) {
            let new = NewFile { path, modified: file.entry.modified, work: format!("{log}-{i}") };
            match self.storage(file.side.other())?.create(&new, &content).await {
                Err(Error::Taken(_)) => {}
                result => return result,
            }
        }
        Err(Error::Taken(transfer.to.clone()))
    }

    /// Deletes a file that has a copy among those that stay, or finds out why
    /// not.
    async fn delete(
        &self,
        i: usize,
        file: &Located,
        stays: &[Located],
        agreed: bool,
        report: Report<'_>,
    ) -> Result<Result<Way, Why>> {
        let storage = self.storage(file.side)?;
        // Held to the end, so that no other file comes in between.
        let _alone = if self.is_online(file.side) { None } else { Some(self.trash.lock().await) };
        if let Some(why) = self.find_copy(file, stays).await? {
            return Ok(Err(why));
        }
        self.note(Event::Begin { file: i, way: Way::Trash }, true, report).await?;
        match storage.trash(&file.entry).await {
            Ok(()) => return Ok(Ok(Way::Trash)),
            Err(Error::NoTrash(_)) if agreed => {}
            Err(error) => return self.why(file.side, error).await.map(Err),
        }
        // This cannot be taken back, so look once more.
        if let Some(why) = self.find_copy(file, stays).await? {
            return Ok(Err(why));
        }
        self.note(Event::Begin { file: i, way: Way::Forever }, true, report).await?;
        match storage.delete_forever(&file.entry).await {
            Ok(()) => Ok(Ok(Way::Forever)),
            Err(error) => self.why(file.side, error).await.map(Err),
        }
    }

    /// Whether the file is not there any more. Fails if its place is not.
    async fn is_gone(&self, file: &Located) -> Result<bool> {
        let is_gone = matches!(self.storage(file.side)?.verify(&file.entry).await, Err(Error::Gone(_)));
        if is_gone {
            self.check_place(file.side).await?;
        }
        Ok(is_gone)
    }

    /// Looks for a copy that stays. Returns why the file has to stay, too, if
    /// there is none.
    async fn find_copy(&self, file: &Located, stays: &[Located]) -> Result<Option<Why>> {
        let own = match self.storage(file.side)?.identity(&file.entry).await {
            Ok(identity) => identity,
            Err(error) => return self.why(file.side, error).await.map(Some),
        };
        let mut why = Why::NoCopy;
        for copy in stays {
            let result = match self.storage(copy.side)?.verify(&copy.entry).await {
                Ok(()) => self.storage(copy.side)?.identity(&copy.entry).await,
                Err(error) => Err(error),
            };
            match result {
                Ok(identity) if identity != own => return Ok(None),
                Ok(_) => why = Why::SameFile,
                // Another copy may do. Without a connection, none can tell.
                Err(error) => {
                    self.why(copy.side, error).await?;
                }
            }
        }
        Ok(Some(why))
    }

    /// Why a file stays because of this error. Returns the error if it is
    /// about the whole place, so that no other file would fare better.
    async fn why(&self, side: Side, error: Error) -> Result<Why> {
        Ok(match error {
            Error::Changed(_) => Why::Changed,
            Error::Gone(_) => {
                self.check_place(side).await?;
                Why::Gone
            }
            Error::NoTrash(_) => Why::NoTrash,
            Error::NotWhole(_) => Why::NotWhole,
            Error::Altered(path) => Why::Altered(path),
            Error::Away
            | Error::Full(_)
            | Error::Offline(_)
            | Error::SignedOut
            | Error::Declined
            | Error::AdminConsent(_)
            | Error::Secrets(_)
            | Error::Log(_)
            | Error::Synced => return Err(error),
            Error::Io(_) | Error::Taken(_) | Error::NoPicture(_) | Error::Refused(_) | Error::Internal(_) => {
                self.check_place(side).await?;
                Why::Failed(error.to_string())
            }
        })
    }

    /// Fails if the folder itself is not there, such as after a drive was
    /// unplugged. Then its files are not gone.
    async fn check_place(&self, side: Side) -> Result<()> {
        match place_of(&self.head.scope, side) {
            Some(place) => place.resolved().await.map(|_| ()),
            None => Ok(()),
        }
    }

    /// Notes what happens to a file. With `sync`, it is on the disk before this
    /// returns. Only then a file may be changed.
    async fn note(&self, event: Event, sync: bool, report: Report<'_>) -> Result<()> {
        let written = {
            let event = event.clone();
            self.write(move |log| log.write(&event, sync)).await
        };
        // What was done was done, but nothing begins that is not in the log.
        if written.is_ok() || !sync {
            let changed = event.apply(&mut self.lock());
            changed.into_iter().for_each(report);
        }
        written
    }

    fn is_online(&self, side: Side) -> bool {
        place_of(&self.head.scope, side).is_some_and(Place::is_online)
    }

    async fn write(&self, write: impl FnOnce(&Log) -> std::io::Result<()> + Send + 'static) -> Result<()> {
        let log = self.log.clone();
        on_thread(move |_| write(&log).map_err(|error| Error::Log(error.to_string()))).await
    }

    fn storage(&self, side: Side) -> Result<&dyn Storage> {
        let storage = self.storages[index(side)].as_deref();
        storage.ok_or_else(|| Error::Internal("the storage of a file is not open".into()))
    }

    fn lock(&self) -> MutexGuard<'_, Vec<State>> {
        self.states.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether something is to be done with files on this side, or with their
/// copies there.
fn concerns(steps: &[Step], side: Side) -> bool {
    steps.iter().any(|step| match step {
        Step::Delete(deletion) => deletion.file.side == side || deletion.stays.iter().any(|copy| copy.side == side),
        Step::Transfer(_) => true,
    })
}

/// The place of a side; within a single folder, there is only the source.
pub fn place_of(scope: &Scope, side: Side) -> Option<&Place> {
    match (scope, side) {
        (Scope::Two { source, .. }, Side::Source) => Some(source),
        (Scope::Two { target, .. }, Side::Target) => Some(target),
        (Scope::One(place), Side::Source) => Some(place),
        (Scope::One(_), Side::Target) => None,
    }
}

fn index(side: Side) -> usize {
    match side {
        Side::Source => 0,
        Side::Target => 1,
    }
}

#[cfg(test)]
mod tests;

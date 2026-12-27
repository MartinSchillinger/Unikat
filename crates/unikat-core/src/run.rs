//! Deletes what a [`Plan`] lists.
//!
//! A [`Run`] goes through the files one by one. Before each one it checks
//! that a copy that stays is still there, unchanged, and really another file.
//! Whatever is not as it was found is left alone, with the reason ([`Why`]).
//!
//! What is about to happen is in the [`log`] before it happens. So after a
//! crash it is clear what was done, and [`Run::resume`] goes on with the
//! rest. If the log cannot be written, nothing more is deleted.
//!
//! Files go to the trash. One that has none stays ([`Why::NoTrash`]) unless
//! the user agreed to lose exactly this file, see [`Run::work`].

pub mod log;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::StreamExt;
use futures_util::stream;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::compare::{Deletion, Located, Plan, Search, Total};
use crate::place::{Overlap, Place, Scope, Side, SyncedFolder, overlap, resolved_synced};
use crate::rules::RuleSet;
use crate::storage::Storage;
use crate::storage::local::on_thread;
use crate::{Error, Result};
use log::{Event, Head, Log};

/// How many files of a OneDrive account go at the same time. Each one takes
/// several requests, and most of the time is spent waiting.
const AT_ONCE_ONLINE: usize = 4;

/// The two ways a file can go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Trash,
    Forever,
}

/// Why a file was not deleted.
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
    /// It could not be deleted, for this reason.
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
    /// It was not deleted.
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
    Done(Outcome),
}

/// What came of a run so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Summary {
    pub trashed: Total,
    pub forever: Total,
    pub left: Total,
    /// What is still to be done.
    pub open: Total,
}

impl Summary {
    pub(crate) fn of(steps: &[Deletion], states: &[State]) -> Self {
        let mut summary = Self::default();
        for (step, state) in steps.iter().zip(states) {
            let total = match state {
                State::Open | State::Begun(_) => &mut summary.open,
                State::Done(Outcome::Deleted(Way::Trash) | Outcome::Presumed(Way::Trash)) => &mut summary.trashed,
                State::Done(Outcome::Deleted(Way::Forever) | Outcome::Presumed(Way::Forever)) => &mut summary.forever,
                State::Done(Outcome::Left(_)) => &mut summary.left,
            };
            *total += Total { files: 1, bytes: step.file().entry.size };
        }
        summary
    }
}

/// A list of files to delete, and what became of each.
pub struct Run {
    head: Head,
    steps: Vec<Deletion>,
    states: Mutex<Vec<State>>,
    /// By side, source first. `None` where nothing is to be done.
    storages: [Option<Arc<dyn Storage>>; 2],
    log: Arc<Log>,
    stop: AtomicBool,
}

/// Called with the position of each file whose [`State`] changed. The run
/// waits for it, so it must not block.
pub type Report<'a> = &'a (dyn Fn(usize) + Send + Sync);

impl Run {
    /// Prepares a run for what `search` found, and starts its log in `folder`.
    /// Deletes nothing yet.
    pub async fn new(search: &Search, scope: Scope, rules: RuleSet, plan: &Plan, folder: PathBuf) -> Result<Self> {
        let steps = plan.deletions().to_vec();
        let storages = Side::BOTH.map(|side| search.storage(side).filter(|_| concerns(&steps, side)).cloned());
        let head = Head { started: Timestamp::now(), scope, rules, steps: steps.len() };
        let (log, steps, head) = on_thread(move |_| Ok((Log::create(&folder, &head, &steps)?, steps, head))).await?;
        Ok(Self {
            head,
            states: Mutex::new(vec![State::Open; steps.len()]),
            steps,
            storages,
            log: Arc::new(log),
            stop: AtomicBool::new(false),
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
            stop: AtomicBool::new(false),
        })
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    /// The files that are to go, in the order of the plan.
    pub fn steps(&self) -> &[Deletion] {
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

    /// Lets [`Self::work`] end once the files it is at are done.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Deletes what is still to be done. Files that the trash refuses go for
    /// good if they are in `agreed`, by position in [`Self::steps`]: the user
    /// was told about exactly these. That also goes for files that an earlier
    /// call left with [`Why::NoTrash`].
    ///
    /// Ends early after [`Self::stop`], and with an error if going on makes no
    /// sense, such as without a connection. It can be called again for the
    /// rest.
    ///
    /// Do not drop the future to stop it: then it is not clear what became of
    /// the files it was at.
    pub async fn work(&self, agreed: HashSet<usize>, report: Report<'_>) -> Result<()> {
        self.stop.store(false, Ordering::Relaxed);
        let locked = self.write(move |log| log.lock()).await;
        let mut result = match locked {
            Ok(()) if !agreed.is_empty() => {
                let mut files: Vec<_> = agreed.iter().copied().collect();
                files.sort_unstable();
                self.write(move |log| log.write(&Event::Agreed { files }, true)).await
            }
            locked => locked,
        };
        for side in Side::BOTH {
            if result.is_ok() {
                result = self.work_on(side, &agreed, report).await;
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

    async fn work_on(&self, side: Side, agreed: &HashSet<usize>, report: Report<'_>) -> Result<()> {
        let states = self.states();
        let todo = states.into_iter().enumerate().filter(|(i, state)| {
            self.steps[*i].file().side == side
                && match state {
                    State::Open | State::Begun(_) => true,
                    State::Done(Outcome::Left(Why::NoTrash)) => agreed.contains(i),
                    State::Done(_) => false,
                }
        });
        let at_once = match place_of(&self.head.scope, side) {
            Some(place) if place.is_online() => AT_ONCE_ONLINE,
            // A trash on this computer is not made for several at once.
            _ => 1,
        };
        let failed = Mutex::new(None);
        stream::iter(todo)
            .take_while(|_| std::future::ready(!self.stop.load(Ordering::Relaxed)))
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

    /// Deletes one file, or finds out why not. An error ends the run.
    async fn step(&self, i: usize, before: State, agreed: bool, report: Report<'_>) -> Result<()> {
        let outcome = self.delete(i, before, agreed, report).await?;
        // This line can wait to reach the disk with the next one. If it is
        // lost, the file is one of those that nobody knows about.
        let event = Event::End { file: i, outcome: outcome.clone() };
        let written = self.write(move |log| log.write(&event, false)).await;
        self.set(i, State::Done(outcome), report);
        written
    }

    async fn delete(&self, i: usize, before: State, agreed: bool, report: Report<'_>) -> Result<Outcome> {
        let step = &self.steps[i];
        let file = step.file();
        let storage = self.storage(file.side)?;
        if let State::Begun(way) = before
            && let Err(Error::Gone(_)) = storage.verify(&file.entry).await
        {
            self.check_place(file.side).await?;
            return Ok(Outcome::Presumed(way));
        }
        if let Some(why) = self.find_copy(step).await? {
            return Ok(Outcome::Left(why));
        }
        self.begin(i, Way::Trash, report).await?;
        match storage.trash(&file.entry).await {
            Ok(()) => return Ok(Outcome::Deleted(Way::Trash)),
            Err(Error::NoTrash(_)) if agreed => {}
            Err(error) => return self.why(file.side, error).await.map(Outcome::Left),
        }
        // This cannot be taken back, so look once more.
        if let Some(why) = self.find_copy(step).await? {
            return Ok(Outcome::Left(why));
        }
        self.begin(i, Way::Forever, report).await?;
        match storage.delete_forever(&file.entry).await {
            Ok(()) => Ok(Outcome::Deleted(Way::Forever)),
            Err(error) => self.why(file.side, error).await.map(Outcome::Left),
        }
    }

    /// Looks for a copy that stays. Returns why the file has to stay, too, if
    /// there is none.
    async fn find_copy(&self, step: &Deletion) -> Result<Option<Why>> {
        let file = step.file();
        let own = match self.storage(file.side)?.identity(&file.entry).await {
            Ok(identity) => identity,
            Err(error) => return self.why(file.side, error).await.map(Some),
        };
        let mut why = Why::NoCopy;
        for copy in step.stays() {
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
            Error::Offline(_)
            | Error::SignedOut
            | Error::Declined
            | Error::AdminConsent(_)
            | Error::Secrets(_)
            | Error::Log(_)
            | Error::Synced => return Err(error),
            Error::Io(_) | Error::NotWhole(_) | Error::NoPicture(_) | Error::Refused(_) | Error::Internal(_) => {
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

    /// Notes that a file is about to go. Only then it may.
    async fn begin(&self, i: usize, way: Way, report: Report<'_>) -> Result<()> {
        self.write(move |log| log.write(&Event::Begin { file: i, way }, true)).await?;
        self.set(i, State::Begun(way), report);
        Ok(())
    }

    fn set(&self, i: usize, state: State, report: Report<'_>) {
        self.lock()[i] = state;
        report(i);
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

/// Whether one of the files, or a copy that stays, is on this side.
fn concerns(steps: &[Deletion], side: Side) -> bool {
    let on_side = |file: &Located| file.side == side;
    steps.iter().any(|step| on_side(step.file()) || step.stays().iter().any(on_side))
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

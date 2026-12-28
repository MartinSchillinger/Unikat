//! The log of a [`Run`](super::Run), a file of its own in the folder `runs`.
//!
//! Every line is JSON. The first one is the [`Head`], then come the files that
//! are to go, together with those that stay, then those that are to be
//! transferred, and then one line for everything that happens. The lines only ever get more, so a crash can cost no more
//! than the last one, and that is one Unikat did not act on yet.
//!
//! While a run works, its log is locked. That tells a run of another Unikat
//! from one that was interrupted.

use std::cmp::Reverse;
use std::fs::{self, File, TryLockError};
use std::io::{self, BufRead, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Outcome, State, Summary, Way};
use crate::compare::{By, Deletion, Located, Step, Transfer};
use crate::place::Scope;
use crate::rules::RuleSet;
use crate::storage::FileEntry;
use crate::{Error, Result};

/// The folder for the logs, in Unikat's data folder.
pub const FOLDER: &str = "runs";

const ENDING: &str = "jsonl";

/// The last line of a log is never longer.
const LONGEST_REST: u64 = 16 * 1024;

/// What a run is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub started: Timestamp,
    pub scope: Scope,
    /// The rules as they were then.
    pub rules: RuleSet,
    /// How many files are to go or to be transferred.
    pub steps: usize,
}

/// Copies of one content.
#[derive(Debug, Serialize, Deserialize)]
struct Content {
    stays: Vec<Located>,
    by: By,
    goes: Vec<Located>,
}

/// A line of the plan.
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    Content(Content),
    Transfer(Transfer),
}

/// What happens in a run. A `file` is its position in the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The user agreed to lose these files for good if there is no trash.
    Agreed {
        files: Vec<usize>,
    },
    /// The file is about to go this way.
    Begin {
        file: usize,
        way: Way,
    },
    /// The file is about to be copied.
    Copy {
        file: usize,
    },
    /// This is the copy of a file that is moved. Now the original can go.
    Copied {
        file: usize,
        copy: FileEntry,
    },
    /// The user stopped the run before the copy was there.
    CalledOff {
        file: usize,
    },
    End {
        file: usize,
        outcome: Outcome,
    },
    /// The run ended, with what it did until then. Without an error, it is
    /// done or the user stopped it.
    Rest {
        at: Timestamp,
        summary: Summary,
        error: Option<String>,
    },
}

impl Event {
    /// Changes the state of the file this is about, and says which one it is.
    /// Does nothing if there is no such file.
    pub(super) fn apply(self, states: &mut [State]) -> Option<usize> {
        let (i, state) = match self {
            Event::Agreed { .. } | Event::Rest { .. } => return None,
            Event::Begin { file, way } => {
                let copy = states.get(file)?.copy().cloned();
                (file, copy.map_or(State::Begun(way), |copy| State::Removing { copy, way }))
            }
            Event::Copy { file } => (file, State::Copying),
            Event::Copied { file, copy } => (file, State::Copied(copy)),
            Event::CalledOff { file } => (file, State::Open),
            Event::End { file, outcome } => (file, State::Done(outcome)),
        };
        *states.get_mut(i)? = state;
        Some(i)
    }
}

/// A log that is written to.
#[derive(Debug)]
pub struct Log {
    file: Mutex<File>,
    path: PathBuf,
}

impl Log {
    /// Starts a log with everything that is to be done. It appears in the
    /// folder only once it is complete.
    pub(super) fn create(folder: &Path, head: &Head, steps: &[Step]) -> Result<Self> {
        fs::create_dir_all(folder).map_err(|error| Error::Log(error.to_string()))?;
        // Two Unikats may start one in the same moment.
        let name = format!("{}-{}", head.started.strftime("%Y-%m-%dT%H-%M-%S-%3f"), std::process::id());
        let (part, path) = (folder.join(format!("{name}.part")), folder.join(format!("{name}.{ENDING}")));
        let written = write_plan(&part, head, steps).and_then(|()| fs::rename(&part, &path));
        if let Err(error) = written {
            fs::remove_file(&part).ok(); // the error that matters is the first one
            return Err(Error::Log(error.to_string()));
        }
        // Otherwise a power cut can take away the whole file. Not every drive
        // can do this, and there is nothing else to try then.
        #[cfg(unix)]
        File::open(folder).and_then(|folder| folder.sync_all()).ok();
        Self::open(&path)
    }

    /// Opens a log to go on with it.
    pub(super) fn open(path: &Path) -> Result<Self> {
        let open = || {
            // Only a file that can be read as well can be locked on Windows.
            let file = File::options().read(true).append(true).open(path)?;
            let log = Self { file: Mutex::new(file), path: path.to_owned() };
            log.lock()?;
            log.drop_unfinished_line()?;
            log.unlock()?;
            Ok(log)
        };
        open().map_err(|error: io::Error| Error::Log(error.to_string()))
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// What a crash left of a line would spoil the next one.
    fn drop_unfinished_line(&self) -> io::Result<()> {
        let mut file = self.file();
        let length = file.metadata()?.len();
        let complete = end_of_last_line(&mut file, length)?;
        if complete < length {
            // Windows does not let a file be cut that is open for appending.
            File::options().write(true).open(&self.path)?.set_len(complete)?;
        }
        Ok(())
    }

    /// Keeps others away from the log. Fails if a run works on it.
    pub(super) fn lock(&self) -> io::Result<()> {
        match self.file().try_lock() {
            // Some network drives cannot lock. Two runs of the same log would
            // still lose nothing: each one checks every file.
            Err(TryLockError::Error(error)) if error.kind() == ErrorKind::Unsupported => Ok(()),
            result => Ok(result?),
        }
    }

    pub(super) fn unlock(&self) -> io::Result<()> {
        match self.file().unlock() {
            Err(error) if error.kind() == ErrorKind::Unsupported => Ok(()),
            result => result,
        }
    }

    /// Adds a line. With `sync`, it is on the disk before this returns.
    pub(super) fn write(&self, event: &Event, sync: bool) -> io::Result<()> {
        let mut file = self.file();
        let mut line = serde_json::to_vec(event)?;
        line.push(b'\n');
        file.write_all(&line)?;
        if sync { file.sync_data() } else { Ok(()) }
    }

    fn file(&self) -> std::sync::MutexGuard<'_, File> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn write_plan(path: &Path, head: &Head, steps: &[Step]) -> io::Result<()> {
    let mut file = BufWriter::new(File::create(path)?);
    write_line(&mut file, head)?;
    let is_same = |a: &Step, b: &Step| match (a, b) {
        (Step::Delete(a), Step::Delete(b)) => Arc::ptr_eq(&a.stays, &b.stays) && a.by == b.by,
        _ => false,
    };
    for same in steps.chunk_by(is_same) {
        let line = match &same[0] {
            Step::Delete(deletion) => Line::Content(Content {
                stays: deletion.stays.to_vec(),
                by: deletion.by,
                goes: same.iter().map(|step| step.file().clone()).collect(),
            }),
            Step::Transfer(transfer) => Line::Transfer(transfer.clone()),
        };
        write_line(&mut file, &line)?;
    }
    file.into_inner().map_err(io::IntoInnerError::into_error)?.sync_all()
}

fn write_line(to: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *to, value)?;
    to.write_all(b"\n")
}

/// Where the last complete line ends.
fn end_of_last_line(file: &mut File, length: u64) -> io::Result<u64> {
    let mut end = length;
    let mut piece = [0; 4096];
    while end > 0 {
        let start = end.saturating_sub(piece.len() as u64);
        let piece = &mut piece[..(end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(piece)?;
        if let Some(at) = piece.iter().rposition(|&byte| byte == b'\n') {
            return Ok(start + at as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

/// A log that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    pub path: PathBuf,
    pub head: Head,
    pub steps: Vec<Step>,
    /// How far each file was.
    pub states: Vec<State>,
    /// When the run ended; `None` if it was interrupted.
    pub ended: Option<Timestamp>,
    /// Why it ended early, if it was not the user.
    pub error: Option<String>,
}

impl Logged {
    pub fn summary(&self) -> Summary {
        Summary::of(&self.steps, &self.states)
    }
}

/// Reads a whole log.
pub fn read(path: &Path) -> Result<Logged> {
    let damaged = |details: String| Error::Log(format!("{}: {details}", path.display()));
    let unreadable = |error: io::Error| damaged(error.to_string());
    let mut lines = BufReader::new(File::open(path).map_err(unreadable)?);
    let mut line = Vec::new();
    let mut next = || -> Result<Option<Vec<u8>>> {
        line.clear();
        lines.read_until(b'\n', &mut line).map_err(unreadable)?;
        // What a crash left of a line says nothing.
        Ok(line.ends_with(b"\n").then(|| line.clone()))
    };
    let head = next()?.ok_or_else(|| damaged("it is empty".into()))?;
    let head: Head = serde_json::from_slice(&head).map_err(|error| damaged(error.to_string()))?;
    let mut steps = Vec::new();
    while steps.len() < head.steps {
        let line = next()?.ok_or_else(|| damaged("the list of files is not complete".into()))?;
        let line = serde_json::from_slice(&line).map_err(|error| damaged(error.to_string()))?;
        let Content { stays, by, goes } = match line {
            Line::Content(content) => content,
            Line::Transfer(transfer) => {
                steps.push(Step::Transfer(transfer));
                continue;
            }
        };
        if stays.is_empty() || goes.is_empty() {
            return Err(damaged("a content without copies".into()));
        }
        let stays: Arc<[Located]> = stays.into();
        steps.extend(goes.into_iter().map(|file| Step::Delete(Deletion { file, stays: stays.clone(), by })));
    }
    let mut states = vec![State::Open; steps.len()];
    let (mut ended, mut error) = (None, None);
    while let Some(event) = next()? {
        let event = serde_json::from_slice(&event).map_err(|error| damaged(error.to_string()))?;
        // Whatever comes after the end belongs to a run that went on.
        (ended, error) = (None, None);
        match event {
            Event::Rest { at, error: why, .. } => (ended, error) = (Some(at), why),
            Event::Agreed { .. } => {}
            event => {
                event.apply(&mut states).ok_or_else(|| damaged("an unknown file".into()))?;
            }
        }
    }
    Ok(Logged { path: path.to_owned(), head, steps, states, ended, error })
}

/// A log in the list of all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub head: Head,
    /// When the run ended and what it did; `None` if it was interrupted.
    pub rest: Option<(Timestamp, Summary)>,
}

/// All logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Logs {
    /// The newest first.
    pub entries: Vec<Entry>,
    /// Those that cannot be read, with the reason.
    pub unreadable: Vec<(PathBuf, String)>,
}

/// Lists the logs in a folder, without those of runs that work right now.
/// Reads only the first and the last line of each, since they can be long.
pub fn list(folder: &Path) -> Result<Logs> {
    let files = match fs::read_dir(folder) {
        Ok(files) => files,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Logs::default()),
        Err(error) => return Err(Error::Log(error.to_string())),
    };
    let mut logs = Logs::default();
    for file in files {
        let path = file.map_err(|error| Error::Log(error.to_string()))?.path();
        if path.extension().is_none_or(|ending| ending != ENDING) {
            continue;
        }
        match look_at(&path) {
            Ok(Some(entry)) => logs.entries.push(entry),
            Ok(None) => {}
            Err(error) => logs.unreadable.push((path, error.to_string())),
        }
    }
    logs.entries.sort_by_key(|entry| Reverse(entry.head.started));
    logs.unreadable.sort();
    Ok(logs)
}

/// `None` if a run works on it right now.
fn look_at(path: &Path) -> io::Result<Option<Entry>> {
    let mut file = File::open(path)?;
    match file.try_lock_shared() {
        Err(TryLockError::WouldBlock) => return Ok(None),
        // See `Log::lock`.
        Err(TryLockError::Error(error)) if error.kind() != ErrorKind::Unsupported => return Err(error),
        _ => {}
    }
    let mut line = Vec::new();
    BufReader::new(&file).read_until(b'\n', &mut line)?;
    let head = serde_json::from_slice(&line)?;
    let start = file.metadata()?.len().saturating_sub(LONGEST_REST);
    file.seek(SeekFrom::Start(start))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    let last = end.strip_suffix(b"\n").and_then(|lines| lines.rsplit(|&byte| byte == b'\n').next());
    let rest = match last.map(serde_json::from_slice) {
        Some(Ok(Event::Rest { at, summary, .. })) => Some((at, summary)),
        _ => None,
    };
    Ok(Some(Entry { path: path.to_owned(), head, rest }))
}

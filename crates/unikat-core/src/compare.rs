//! Finds files with identical content and applies the rules to them.
//!
//! A [`Search`] lists its places and compares what it found. It changes
//! nothing. The result is a [`Comparison`]: every content that is there more
//! than once as a [`Duplicate`], with what the rules or the user decided for
//! it. The user can decide otherwise until [`Comparison::plan`] makes a list
//! of what is to be done.
//!
//! What keeps files safe here:
//!
//! * A decision names the copies that *stay*, and there is always one.
//! * Files that could be one and the same file are never decided
//!   ([`State::SameFile`]).
//! * What could not be checked is in [`Comparison::unchecked`], and takes no
//!   part in anything else.

mod folders;
mod judging;
mod plan;
mod transfers;

pub use folders::{FolderHit, FolderPair, FolderSide};
pub use judging::{Choice, Judging, Verdict};
pub use plan::{Deletion, Plan, Step, Total, Transfer, Untouched};
pub use transfers::Kind;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::StreamExt;
use futures_util::future::join;
use futures_util::stream;
use serde::{Deserialize, Serialize};

use crate::names::{self, Folders};
use crate::place::{Overlap, Place, Scope, Side, SyncedFolder, overlap, resolved_synced};
use crate::rules::{OneDriveCheck, RuleSet};
use crate::storage::{Checksum, ChecksumKind, FileEntry, FileIdentity, Found, Reason, Storage, Unchecked};
use crate::{Error, Result};
use folders::FolderIndex;
use transfers::{Known, Mark};

/// How many files are read at the same time.
const AT_ONCE: usize = 4;

/// How far a search is. Reported often, for every file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// So many files were found on this side so far.
    Listed { side: Side, files: usize },
    /// So much of what has to be read for the comparison was read.
    Compared { done: Total, of: Total },
}

/// Gets every [`Progress`]. It is called while the search waits for it, so it
/// must not block.
pub type Report<'a> = &'a (dyn Fn(Progress) + Send + Sync);

/// A place with the way to its files.
#[derive(Clone)]
struct Location {
    place: Place,
    storage: Arc<dyn Storage>,
}

/// A search, ready to run.
pub struct Search {
    /// One place, or the source and the target.
    locations: Vec<Location>,
    rules: RuleSet,
    /// How far the two places are the same files, if they are.
    overlap: Option<Overlap>,
}

impl Search {
    /// Prepares a search. `open` gives the storage of a place, and `synced`
    /// names all folders on this computer that are synchronized with OneDrive,
    /// see [`synced_folders`](crate::onedrive::synced_folders). Fails if a
    /// local folder is not there.
    pub async fn new<F: Future<Output = Result<Arc<dyn Storage>>>>(
        scope: &Scope,
        rules: RuleSet,
        synced: &[SyncedFolder],
        mut open: impl FnMut(Place) -> F,
    ) -> Result<Self> {
        let places = match scope {
            Scope::Two { source, target } => vec![source, target],
            Scope::One(place) => vec![place],
        };
        let mut locations = Vec::new();
        for place in places {
            let place = place.resolved().await?;
            locations.push(Location { storage: open(place.clone()).await?, place });
        }
        let synced = resolved_synced(synced).await?;
        let overlap = match &locations[..] {
            // Overlapping folders are told apart file by file, by identity.
            [source, target] => overlap(&source.place, &target.place, &synced),
            _ => None,
        };
        Ok(Self { locations, rules, overlap })
    }

    /// Lists and compares the files. Dropping the future cancels the search.
    pub async fn run(&self, report: Report<'_>) -> Comparison {
        let mut comparison = Comparison {
            rules: self.rules.clone(),
            two: self.locations.len() == 2,
            synced: self.is_synced(),
            apart: self.locations.len() == 2 && self.overlap.is_none(),
            online: Side::BOTH.map(|side| self.at(side).is_some_and(|location| location.place.is_online())),
            confirmed: false,
            files: Vec::new(),
            duplicates: Vec::new(),
            positions: HashMap::new(),
            unchecked: Vec::new(),
            incomplete: Vec::new(),
            unknown_exclusions: Vec::new(),
            contents: 0,
            folders: FolderIndex::default(),
            known: Default::default(),
            marks: BTreeMap::new(),
            assigned: Default::default(),
        };
        // What cannot be confirmed by bytes, since it is not online, was read
        // already.
        comparison.confirmed =
            self.rules.onedrive_check == OneDriveCheck::Checksum || comparison.online == [false, false];

        let (source, target) = join(self.list(Side::Source, report), self.list(Side::Target, report)).await;
        let mut left_out = HashSet::new();
        for (side, (found, result)) in [(Side::Source, source), (Side::Target, target)] {
            comparison.add(side, found, &mut left_out);
            if let Err(error) = result {
                comparison.incomplete.push((side, error));
            }
        }
        comparison.find_unknown_exclusions(&left_out);

        // A file can only have a copy if another one has the same size.
        let mut sizes: HashMap<u64, usize> = HashMap::new();
        for file in &comparison.files {
            *sizes.entry(file.entry.size).or_default() += 1;
        }
        let (alone, candidates): (Vec<usize>, Vec<usize>) =
            (0..comparison.files.len()).partition(|&i| sizes[&comparison.files[i].entry.size] == 1);
        for i in alone {
            comparison.files[i].content = Some(comparison.contents);
            comparison.contents += 1;
        }
        let kind = if comparison.online == [false, false] { ChecksumKind::Blake3 } else { ChecksumKind::QuickXor };
        let candidates = candidates.iter().map(|&i| (i, comparison.files[i].side, &comparison.files[i].entry));
        let sums = self.checksums(candidates.collect(), kind, report).await;
        comparison.set_contents(sums, |file| file.entry.size);

        self.identify(&mut comparison).await;
        comparison.group();
        comparison
    }

    /// Reads what seems to be the same byte by byte, for
    /// [`OneDriveCheck::Bytes`]. This downloads what
    /// [`Comparison::to_download`] says, so the user has to agree first. Until
    /// [`Comparison::confirm`] gets the result, those files are
    /// [`State::Unconfirmed`]. Dropping the future calls it off and changes
    /// nothing.
    ///
    /// "Byte by byte" is a cryptographic checksum of all bytes on both sides,
    /// so that each file is read once, however many copies there are.
    pub async fn read(&self, files: Unconfirmed, report: Report<'_>) -> Confirmation {
        let files = files.0.iter().map(|(i, file)| (*i, file.side, &file.entry));
        Confirmation(self.checksums(files.collect(), ChecksumKind::Blake3, report).await)
    }

    /// The files of a side, if it was searched. What is done to a file goes
    /// through the storage it was found with.
    pub fn storage(&self, side: Side) -> Option<&Arc<dyn Storage>> {
        self.at(side).map(|location| &location.storage)
    }

    /// Whether one place is synchronized with the other, so that nothing can
    /// be deleted at all.
    pub fn is_synced(&self) -> bool {
        self.overlap == Some(Overlap::Synced)
    }

    fn at(&self, side: Side) -> Option<&Location> {
        self.locations.get(match side {
            Side::Source => 0,
            Side::Target => 1,
        })
    }

    async fn list(&self, side: Side, report: Report<'_>) -> (Vec<Found>, Result<()>) {
        let Some(location) = self.at(side) else { return (Vec::new(), Ok(())) };
        let found = Mutex::new(Vec::new());
        let result = location
            .storage
            .list(&|item| {
                let files = {
                    let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
                    found.push(item);
                    found.len()
                };
                report(Progress::Listed { side, files });
            })
            .await;
        (found.into_inner().unwrap_or_else(PoisonError::into_inner), result)
    }

    /// The checksums of these files, read where they are not known.
    async fn checksums(
        &self,
        files: Vec<(usize, Side, &FileEntry)>,
        kind: ChecksumKind,
        report: Report<'_>,
    ) -> Vec<(usize, Result<Checksum>)> {
        let mut sums = Vec::new();
        let mut unknown = Vec::new();
        for (i, side, entry) in files {
            match entry.checksum.filter(|sum| sum.kind() == kind) {
                Some(sum) => sums.push((i, Ok(sum))),
                None => unknown.push((i, side, entry)),
            }
        }

        let of = unknown.iter().map(|(_, _, entry)| entry.size).collect();
        let mut done = Total::default();
        report(Progress::Compared { done, of });
        let unknown = &unknown;
        let mut reading = stream::iter(0..unknown.len())
            .map(|position| async move {
                let (i, side, entry) = unknown[position];
                (i, entry.size, self.found_with(side).checksum(entry, kind).await)
            })
            .buffer_unordered(AT_ONCE);
        while let Some((i, size, sum)) = reading.next().await {
            done.add(size);
            report(Progress::Compared { done, of });
            sums.push((i, sum));
        }
        // In the order of the files again, however long each one took.
        sums.sort_by_key(|&(i, _)| i);
        sums
    }

    /// Finds out which of the files with the same content are really several.
    async fn identify(&self, comparison: &mut Comparison) {
        let mut identities: Vec<_> = {
            let comparison = &*comparison;
            stream::iter(comparison.repeated())
                .map(|i| async move {
                    let file = &comparison.files[i];
                    (i, self.found_with(file.side).identity(&file.entry).await)
                })
                .buffer_unordered(AT_ONCE)
                .collect()
                .await
        };
        identities.sort_by_key(|&(i, _)| i);
        for (i, identity) in identities {
            match identity {
                Ok(identity) => comparison.files[i].identity = Some(identity),
                Err(error) => comparison.fail(i, error),
            }
        }
    }

    fn found_with(&self, side: Side) -> &dyn Storage {
        // Files come only from sides that were listed.
        &*self.at(side).expect("a file has a side that was searched").storage
    }
}

/// What has to be read before it is certain that it is the same, see
/// [`Comparison::unconfirmed`].
pub struct Unconfirmed(Vec<(usize, Located)>);

/// What [`Search::read`] found out.
pub struct Confirmation(Vec<(usize, Result<Checksum>)>);

/// Names a file within its [`Comparison`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileId(usize);

/// A file with the side it is on. Within a single folder, that is always the
/// source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Located {
    pub side: Side,
    pub entry: FileEntry,
}

struct File {
    side: Side,
    entry: FileEntry,
    /// The same number means the same content. `None` if it is not known.
    content: Option<usize>,
    /// Known where the content is there more than once.
    identity: Option<FileIdentity>,
}

/// Who decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Rule,
    User,
}

/// What happens to the copies of one content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// The user has to decide.
    Open,
    /// These copies stay, and all others go. There is always at least one.
    Keep { copies: Vec<FileId>, by: By },
    /// Some of the copies are one and the same file, reached in two ways, or
    /// one place is synchronized with the other. Nothing is deleted.
    SameFile,
    /// The files still have to be compared byte by byte, see
    /// [`Search::read`]. Nothing is deleted before.
    Unconfirmed,
}

/// A content that is there more than once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Duplicate {
    copies: Vec<FileId>,
    size: u64,
    state: State,
}

impl Duplicate {
    /// All copies, those in the source first and then by path.
    pub fn copies(&self) -> &[FileId] {
        &self.copies
    }

    /// The size of one copy.
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Whether the user can decide which copies stay.
    pub fn is_decidable(&self) -> bool {
        matches!(self.state, State::Open | State::Keep { .. })
    }

    /// Whether this copy goes, as things stand.
    pub fn goes(&self, copy: FileId) -> bool {
        matches!(&self.state, State::Keep { copies, .. } if self.copies.contains(&copy) && !copies.contains(&copy))
    }
}

/// What a [`Search`] found.
pub struct Comparison {
    rules: RuleSet,
    two: bool,
    synced: bool,
    /// Whether there are two places that have no file in common.
    apart: bool,
    /// By side, source first.
    online: [bool; 2],
    confirmed: bool,
    files: Vec<File>,
    duplicates: Vec<Duplicate>,
    /// The position of a content in `duplicates`.
    positions: HashMap<usize, usize>,
    unchecked: Vec<(Side, Unchecked)>,
    incomplete: Vec<(Side, Error)>,
    unknown_exclusions: Vec<String>,
    /// How many contents there are, for the number of the next one.
    contents: usize,
    folders: FolderIndex,
    /// Every name that was found, by side, also of what the rules leave out.
    known: [Known; 2],
    /// What the user wants to be transferred.
    marks: BTreeMap<FileId, Mark>,
    /// The counterparts the user gave to folders, by side and path.
    assigned: [BTreeMap<String, String>; 2],
}

impl Comparison {
    pub fn file(&self, id: FileId) -> (Side, &FileEntry) {
        let file = &self.files[id.0];
        (file.side, &file.entry)
    }

    /// Everything that is there more than once, by the path of the first copy.
    /// The position in this list names a duplicate for [`Self::decide`], until
    /// [`Self::confirm`].
    pub fn duplicates(&self) -> &[Duplicate] {
        &self.duplicates
    }

    /// How much space the copies take that are there in addition to one of
    /// each. Files that could be the same one do not count.
    pub fn redundant(&self) -> Total {
        let copies = self.duplicates.iter().filter(|duplicate| duplicate.state != State::SameFile);
        copies.flat_map(|duplicate| duplicate.copies[1..].iter().map(|_| duplicate.size)).collect()
    }

    /// What could not be compared, with the reason. It stays as it is.
    pub fn unchecked(&self) -> &[(Side, Unchecked)] {
        &self.unchecked
    }

    /// The sides that could not be listed to the end. Copies that were found
    /// are still copies, but nothing on the other side counts as missing here.
    pub fn incomplete(&self) -> &[(Side, Error)] {
        &self.incomplete
    }

    /// Folders the rules leave out that are nowhere, such as misspelled ones.
    /// The user should know, since they may count on them to be left alone.
    pub fn unknown_exclusions(&self) -> &[String] {
        &self.unknown_exclusions
    }

    /// Whether one place is synchronized with the other, so that nothing can
    /// be deleted at all.
    pub fn is_synced(&self) -> bool {
        self.synced
    }

    /// What [`Search::read`] would download. Nothing if it is not needed.
    pub fn to_download(&self) -> Total {
        let online = |&id: &FileId| self.online[side_index(self.files[id.0].side)];
        self.unconfirmed_files().filter(online).map(|id| self.files[id.0].entry.size).collect()
    }

    /// What [`Search::read`] has to read, for [`Self::confirm`].
    pub fn unconfirmed(&self) -> Unconfirmed {
        Unconfirmed(self.unconfirmed_files().map(|id| (id.0, self.located(id))).collect())
    }

    /// Takes over what [`Search::read`] found out about the
    /// [`Self::unconfirmed`] files of this comparison. What was decided about
    /// others stays decided.
    pub fn confirm(&mut self, confirmation: Confirmation) {
        if self.confirmed {
            return;
        }
        let certain = std::mem::take(&mut self.duplicates).into_iter().filter(|d| d.state != State::Unconfirmed);
        let mut certain: HashMap<_, _> = certain.map(|duplicate| (duplicate.copies, duplicate.state)).collect();
        // Files stay apart that were apart before.
        self.set_contents(confirmation.0, |file| file.content);
        self.confirmed = true;
        self.group();
        for duplicate in &mut self.duplicates {
            if let Some(state) = certain.remove(&duplicate.copies) {
                duplicate.state = state;
            }
        }
    }

    /// Decides which copies stay; all others go. Says `false` and changes
    /// nothing if that is not possible: at least one has to stay, and some
    /// duplicates cannot be decided (see [`State`]).
    #[must_use]
    pub fn decide(&mut self, duplicate: usize, keep: &[FileId]) -> bool {
        let Some(duplicate) = self.duplicates.get_mut(duplicate) else { return false };
        if !duplicate.is_decidable() || keep.is_empty() || !keep.iter().all(|copy| duplicate.copies.contains(copy)) {
            return false;
        }
        let copies = duplicate.copies.iter().copied().filter(|copy| keep.contains(copy)).collect();
        duplicate.state = State::Keep { copies, by: By::User };
        true
    }

    /// Leaves a duplicate undecided, also where a rule would decide.
    pub fn leave_open(&mut self, duplicate: usize) {
        if let Some(duplicate) = self.duplicates.get_mut(duplicate)
            && matches!(duplicate.state, State::Keep { .. })
        {
            duplicate.state = State::Open;
        }
    }

    /// Takes back what the user decided, so that the rules count again.
    pub fn reset(&mut self, duplicate: usize) {
        let Some(found) = self.duplicates.get(duplicate) else { return };
        let state = self.initial_state(&found.copies);
        self.duplicates[duplicate].state = state;
    }

    /// Takes over what a side listed, without what the rules leave out.
    /// `left_out` collects the folders that were.
    fn add(&mut self, side: Side, found: Vec<Found>, left_out: &mut HashSet<String>) {
        let excluded = Folders::new(&self.rules.excluded);
        for item in found {
            self.known[side_index(side)].add(match &item {
                Found::File(entry) => &entry.path,
                Found::Unchecked(unchecked) => &unchecked.path,
            });
            match item {
                Found::File(entry) if excluded.contain(&entry.path) => {
                    left_out.insert(names::key(names::parent(&entry.path)));
                }
                Found::File(entry) => {
                    if self.rules.includes(entry.name(), entry.size) {
                        self.files.push(File { side, entry, content: None, identity: None });
                    }
                }
                Found::Unchecked(unchecked) => {
                    if unchecked.reason == Reason::Excluded || excluded.contain(&unchecked.path) {
                        left_out.insert(names::key(&unchecked.path));
                    } else if self.concerns(&unchecked) {
                        self.unchecked.push((side, unchecked));
                    }
                }
            }
        }
        // Lists come in any order, but the result should not.
        self.files.sort_by(|a, b| (a.side, &a.entry.path).cmp(&(b.side, &b.entry.path)));
        self.unchecked.sort_by(|(a, one), (b, other)| (a, &one.path).cmp(&(b, &other.path)));
    }

    /// Whether the rules look at something that could not be compared. Where
    /// it could be a folder, its name says nothing about what is in it.
    fn concerns(&self, unchecked: &Unchecked) -> bool {
        match unchecked.reason {
            Reason::Placeholder | Reason::NoChecksum => self.rules.files.include(names::name(&unchecked.path)),
            _ => true,
        }
    }

    fn find_unknown_exclusions(&mut self, left_out: &HashSet<String>) {
        // In what is missing from a list, there could be any folder.
        if !self.incomplete.is_empty() {
            return;
        }
        let is_known = |folder: &&String| {
            let folder = names::key(folder.trim_matches('/'));
            // A folder can be left out with one around it, too.
            left_out.iter().any(|path| names::is_within(path, &folder) || names::is_within(&folder, path))
        };
        self.unknown_exclusions = self.rules.excluded.iter().filter(|folder| !is_known(folder)).cloned().collect();
    }

    /// Numbers the contents by checksum. Files that differ in `apart` are
    /// different, whatever the checksum says.
    fn set_contents<T: Eq + std::hash::Hash>(&mut self, sums: Vec<(usize, Result<Checksum>)>, apart: fn(&File) -> T) {
        let mut contents = HashMap::new();
        for (i, sum) in sums {
            match sum {
                Ok(sum) => {
                    let content = *contents.entry((apart(&self.files[i]), sum)).or_insert_with(|| {
                        self.contents += 1;
                        self.contents - 1
                    });
                    self.files[i].content = Some(content);
                }
                Err(error) => self.fail(i, error),
            }
        }
    }

    /// The file could not be compared after all.
    fn fail(&mut self, i: usize, error: Error) {
        let file = &mut self.files[i];
        file.content = None;
        let reason = match error {
            Error::Changed(_) | Error::Gone(_) => Reason::Changed,
            error => Reason::Unreadable(error.to_string()),
        };
        self.unchecked.push((file.side, Unchecked { path: file.entry.path.clone(), reason }));
    }

    /// The files whose content is there more than once.
    fn repeated(&self) -> Vec<usize> {
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for content in self.files.iter().filter_map(|file| file.content) {
            *counts.entry(content).or_default() += 1;
        }
        let is_repeated = |&i: &usize| self.files[i].content.is_some_and(|content| counts[&content] > 1);
        (0..self.files.len()).filter(is_repeated).collect()
    }

    /// Puts files with the same content together, and applies the rules.
    fn group(&mut self) {
        let mut groups: Vec<Vec<FileId>> = Vec::new();
        let mut positions = HashMap::new();
        for i in self.repeated() {
            let Some(content) = self.files[i].content else { continue };
            let position = *positions.entry(content).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[position].push(FileId(i));
        }
        self.duplicates = groups
            .into_iter()
            .map(|copies| Duplicate {
                size: self.files[copies[0].0].entry.size,
                state: self.initial_state(&copies),
                copies,
            })
            .collect();
        self.positions = positions;
        self.folders = FolderIndex::new(&self.files, &self.unchecked, &self.incomplete);
    }

    /// What the rules say about these copies.
    fn initial_state(&self, copies: &[FileId]) -> State {
        let identities: HashSet<_> = copies.iter().map(|id| &self.files[id.0].identity).collect();
        // One that is not known would be `None` and could be any of them.
        if self.synced || identities.len() < copies.len() || identities.contains(&None) {
            return State::SameFile;
        }
        if !self.confirmed && copies.iter().any(|id| self.online[side_index(self.files[id.0].side)]) {
            return State::Unconfirmed;
        }
        let entry = |id: &FileId| &self.files[id.0].entry;
        let keep = if self.two {
            let copies: Vec<_> = copies.iter().map(|id| (self.files[id.0].side, entry(id))).collect();
            self.rules.keep_of_two(&copies)
        } else {
            self.rules.keep_of_one(&copies.iter().map(entry).collect::<Vec<_>>()).map(|one| vec![one])
        };
        match keep {
            Some(keep) => State::Keep { copies: keep.into_iter().map(|i| copies[i]).collect(), by: By::Rule },
            None => State::Open,
        }
    }

    fn unconfirmed_files(&self) -> impl Iterator<Item = FileId> {
        self.duplicates.iter().filter(|duplicate| duplicate.state == State::Unconfirmed).flat_map(|d| d.copies.clone())
    }

    fn located(&self, id: FileId) -> Located {
        let (side, entry) = self.file(id);
        Located { side, entry: entry.clone() }
    }
}

fn side_index(side: Side) -> usize {
    match side {
        Side::Source => 0,
        Side::Target => 1,
    }
}

#[cfg(test)]
mod tests;

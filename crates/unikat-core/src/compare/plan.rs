//! The list of what is to be done, for the dry run and for doing it.

use std::iter::Sum;
use std::ops::AddAssign;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{By, Comparison, Kind, Located, State};
use crate::names;
use crate::place::Side;
use crate::storage::Unchecked;

/// A number of files and how large they are together, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Total {
    pub files: usize,
    pub bytes: u64,
}

impl Total {
    pub(super) fn add(&mut self, size: u64) {
        *self += Total { files: 1, bytes: size };
    }
}

impl AddAssign for Total {
    fn add_assign(&mut self, other: Self) {
        self.files += other.files;
        // Sizes come from servers, too.
        self.bytes = self.bytes.saturating_add(other.bytes);
    }
}

/// Adds up the sizes of files.
impl FromIterator<u64> for Total {
    fn from_iter<I: IntoIterator<Item = u64>>(sizes: I) -> Self {
        sizes.into_iter().map(|bytes| Total { files: 1, bytes }).sum()
    }
}

impl Sum for Total {
    fn sum<I: Iterator<Item = Self>>(totals: I) -> Self {
        totals.fold(Total::default(), |mut sum, total| {
            sum += total;
            sum
        })
    }
}

/// A file that is to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deletion {
    pub(crate) file: Located,
    /// Shared, since there can be thousands of copies of one content.
    pub(crate) stays: Arc<[Located]>,
    pub(crate) by: By,
}

impl Deletion {
    pub fn file(&self) -> &Located {
        &self.file
    }

    /// The copies that stay, at least one. Right before the file goes, one of
    /// them has to pass [`Storage::verify`](crate::storage::Storage::verify).
    pub fn stays(&self) -> &[Located] {
        &self.stays
    }

    pub fn by(&self) -> By {
        self.by
    }
}

/// A file that is to get to the other side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    pub(crate) file: Located,
    pub(crate) to: String,
    pub(crate) kind: Kind,
}

impl Transfer {
    /// The original.
    pub fn file(&self) -> &Located {
        &self.file
    }

    /// The path the copy will have on the other side. If the name is taken by
    /// then, it gets another one.
    pub fn to(&self) -> &str {
        &self.to
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether the copy gets another name, since a file has that one.
    pub fn is_renamed(&self) -> bool {
        names::name(&self.to) != self.file.entry.name()
    }
}

/// One thing that is to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Delete(Deletion),
    Transfer(Transfer),
}

impl Step {
    /// The file that goes or is transferred.
    pub fn file(&self) -> &Located {
        match self {
            Step::Delete(deletion) => &deletion.file,
            Step::Transfer(transfer) => &transfer.file,
        }
    }

    /// Whether the file is not there any more once this is done.
    pub fn removes(&self) -> bool {
        self.transfer().is_none_or(|transfer| transfer.kind == Kind::Move)
    }

    pub fn deletion(&self) -> Option<&Deletion> {
        match self {
            Step::Delete(deletion) => Some(deletion),
            Step::Transfer(_) => None,
        }
    }

    pub fn transfer(&self) -> Option<&Transfer> {
        match self {
            Step::Delete(_) => None,
            Step::Transfer(transfer) => Some(transfer),
        }
    }
}

/// What stays as it is although it is there twice, or could be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Untouched {
    /// The user has not decided about these copies.
    Open(Vec<Located>),
    /// See [`State::SameFile`].
    SameFile(Vec<Located>),
    /// See [`State::Unconfirmed`].
    Unconfirmed(Vec<Located>),
    Unchecked(Side, Unchecked),
}

/// What is to be done, as decided when it was made. It holds the files as
/// they were found, so that nothing happens to one that changed since.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    deletions: Vec<Deletion>,
    transfers: Vec<Transfer>,
    untouched: Vec<Untouched>,
}

impl Plan {
    pub fn deletions(&self) -> &[Deletion] {
        &self.deletions
    }

    pub fn transfers(&self) -> &[Transfer] {
        &self.transfers
    }

    /// All that is to be done, the deletions first.
    pub fn steps(&self) -> Vec<Step> {
        let deletions = self.deletions.iter().cloned().map(Step::Delete);
        deletions.chain(self.transfers.iter().cloned().map(Step::Transfer)).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.deletions.is_empty() && self.transfers.is_empty()
    }

    pub fn untouched(&self) -> &[Untouched] {
        &self.untouched
    }

    /// What is deleted on this side, without the originals of what is moved.
    pub fn deleted(&self, side: Side) -> Total {
        self.deletions.iter().filter(|d| d.file.side == side).map(|d| d.file.entry.size).collect()
    }

    /// What is transferred in this way from this side to the other.
    pub fn transferred(&self, side: Side, kind: Kind) -> Total {
        let transfers = self.transfers.iter().filter(|t| t.file.side == side && t.kind == kind);
        transfers.map(|t| t.file.entry.size).collect()
    }
}

impl Comparison {
    /// Lists what would be done now. This changes nothing.
    pub fn plan(&self) -> Plan {
        let mut plan = Plan::default();
        for duplicate in self.duplicates() {
            let located = |ids: &[_]| ids.iter().map(|&id| self.located(id)).collect::<Vec<_>>();
            match duplicate.state() {
                State::Keep { copies, by } => {
                    let stays: Arc<[Located]> = located(copies).into();
                    let goes = duplicate.copies().iter().filter(|&&copy| duplicate.goes(copy));
                    plan.deletions.extend(goes.map(|&copy| Deletion {
                        file: self.located(copy),
                        stays: stays.clone(),
                        by: *by,
                    }));
                }
                State::Open => plan.untouched.push(Untouched::Open(located(duplicate.copies()))),
                State::SameFile => plan.untouched.push(Untouched::SameFile(located(duplicate.copies()))),
                State::Unconfirmed => plan.untouched.push(Untouched::Unconfirmed(located(duplicate.copies()))),
            }
        }
        plan.transfers = self.planned_transfers();
        plan.untouched
            .extend(self.unchecked().iter().map(|(side, unchecked)| Untouched::Unchecked(*side, unchecked.clone())));
        plan
    }
}

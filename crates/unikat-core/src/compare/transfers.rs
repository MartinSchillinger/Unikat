//! Which missing files get to the other side, and under which names.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{Comparison, FileId, Transfer, side_index};
use crate::names::{self, key, numbered};

/// How a file gets to the other side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Copy,
    /// Copies the file, checks the copy, and then deletes the original.
    Move,
}

/// What the user wants to happen with a missing file.
pub(super) struct Mark {
    kind: Kind,
    /// The folder on the other side, as far as it is there.
    folder: String,
}

/// Every file and folder that was found on a side, by the [`key`] of its path.
/// There can be several with one key where upper and lower case differ.
#[derive(Default)]
pub(super) struct Known(HashMap<String, Vec<String>>);

impl Known {
    pub fn add(&mut self, path: &str) {
        let mut path = path;
        while !path.is_empty() {
            let paths = self.0.entry(key(path)).or_default();
            // Then the folders above it are known, too.
            if paths.iter().any(|known| known == path) {
                return;
            }
            paths.push(path.to_owned());
            path = names::parent(path);
        }
    }

    /// The path as this side writes it, as far as it is there. So no second
    /// folder appears next to one that differs only in upper and lower case.
    fn written(&self, path: &str) -> String {
        path.split('/').filter(|name| !name.is_empty()).fold(String::new(), |folder, name| {
            let path = names::join(&folder, name);
            match self.0.get(&key(&path)) {
                Some(known) if !known.contains(&path) => known[0].clone(),
                _ => path,
            }
        })
    }
}

impl Comparison {
    /// Whether anything can be transferred at all: there have to be two places
    /// that have no file in common.
    pub fn can_transfer(&self) -> bool {
        self.apart
    }

    /// Marks missing files to be transferred to this folder on the other side,
    /// or takes that back. Without a folder, they go to the one with the same
    /// path as their own, which is created. Says how many of the files have
    /// the mark now; those that are not missing cannot.
    pub fn transfer(&mut self, files: &[FileId], folder: Option<&str>, kind: Option<Kind>) -> usize {
        let mut marked = 0;
        for &id in files {
            self.marks.remove(&id);
            let Some(kind) = kind.filter(|_| self.apart && self.is_missing(id, folder)) else { continue };
            let folder = folder.unwrap_or_else(|| names::parent(&self.files[id.0].entry.path)).to_owned();
            self.marks.insert(id, Mark { kind, folder });
            marked += usize::from(self.transfer_of(id).is_some());
        }
        marked
    }

    /// How a file is to be transferred. `None` also if it is deleted.
    pub fn transfer_of(&self, id: FileId) -> Option<Kind> {
        let mark = self.marks.get(&id)?;
        (!self.goes(id) && self.is_missing(id, Some(&mark.folder))).then_some(mark.kind)
    }

    /// Whether the file is deleted as one of several copies, as things stand.
    pub fn goes(&self, id: FileId) -> bool {
        let position = self.files[id.0].content.and_then(|content| self.positions.get(&content));
        position.is_some_and(|&position| self.duplicates[position].goes(id))
    }

    /// Whether the user chose files to be transferred, or which folders belong
    /// together.
    pub fn has_folder_choices(&self) -> bool {
        !self.marks.is_empty() || self.assigned.iter().any(|assigned| !assigned.is_empty())
    }

    pub(super) fn planned_transfers(&self) -> Vec<Transfer> {
        let mut planned = [HashSet::new(), HashSet::new()];
        let marks = self.marks.iter().filter_map(|(&id, mark)| Some((id, mark, self.transfer_of(id)?)));
        marks
            .map(|(id, mark, kind)| {
                let file = self.located(id);
                let there = side_index(file.side.other());
                let (known, planned) = (&self.known[there], &mut planned[there]);
                let wanted = names::join(&known.written(&mark.folder), file.entry.name());
                let to = (1..)
                    .map(|number| numbered(&wanted, number))
                    .find(|path| !known.0.contains_key(&key(path)) && planned.insert(key(path)))
                    .expect("there is always another number");
                Transfer { file, to, kind }
            })
            .collect()
    }
}

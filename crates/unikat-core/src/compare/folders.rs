//! Which folders of two places belong together, and what one of them lacks.
//!
//! A folder here is the files directly in it. Those in the folders below
//! belong to these, so no file counts twice.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::{Comparison, File, FileId, side_index};
use crate::Error;
use crate::names::{key, name, parent};
use crate::place::Side;
use crate::storage::Unchecked;

/// Everything about the folders of a comparison, by side.
#[derive(Default)]
pub(super) struct FolderIndex([SideIndex; 2]);

#[derive(Default)]
struct SideIndex {
    /// By path. In order, so that the result has one.
    folders: BTreeMap<String, Folder>,
    /// The paths of the folders with this [`key`]. There can be several where
    /// upper and lower case differ.
    by_key: HashMap<String, Vec<String>>,
    /// Where a content is.
    contents: HashMap<usize, Vec<FileId>>,
    incomplete: bool,
    /// The keys of the paths and names of what could not be compared. Below
    /// such a path there can be more, if it is a folder.
    unchecked_paths: HashSet<String>,
    unchecked_names: HashSet<String>,
    /// The sizes of the files among them, where they are known.
    unchecked_sizes: HashSet<u64>,
}

#[derive(Default)]
struct Folder {
    files: Vec<FileId>,
    /// What could not be compared, files included that are in `files`.
    unchecked: usize,
}

impl FolderIndex {
    pub fn new(files: &[File], unchecked: &[(Side, Unchecked)], incomplete: &[(Side, Error)]) -> Self {
        let mut index = Self::default();
        for (i, file) in files.iter().enumerate() {
            let side = &mut index.0[side_index(file.side)];
            side.folder(parent(&file.entry.path)).files.push(FileId(i));
            match file.content {
                Some(content) => side.contents.entry(content).or_default().push(FileId(i)),
                None => {
                    side.unchecked_sizes.insert(file.entry.size);
                }
            }
        }
        for (side, unchecked) in unchecked {
            let side = &mut index.0[side_index(*side)];
            // It can be the only thing that is known of its folder.
            side.folder(parent(&unchecked.path)).unchecked += 1;
            let path = key(&unchecked.path);
            side.unchecked_names.insert(name(&path).to_owned());
            side.unchecked_paths.insert(path);
        }
        for (side, _) in incomplete {
            index.0[side_index(*side)].incomplete = true;
        }
        for side in &mut index.0 {
            for path in side.folders.keys() {
                side.by_key.entry(key(path)).or_default().push(path.clone());
            }
        }
        index
    }

    fn at(&self, side: Side) -> &SideIndex {
        &self.0[side_index(side)]
    }
}

impl SideIndex {
    fn folder(&mut self, path: &str) -> &mut Folder {
        if !self.folders.contains_key(path) {
            self.folders.insert(path.to_owned(), Folder::default());
        }
        self.folders.get_mut(path).expect("it was just added")
    }

    /// The folder at the same path, however that is written here.
    fn at_path(&self, path: &str) -> Option<&str> {
        if let Some((path, _)) = self.folders.get_key_value(path) {
            return Some(path);
        }
        match &self.by_key.get(&key(path))?[..] {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Whether something that could not be compared may be at this path.
    fn may_hide(&self, path: &str) -> bool {
        let path = key(path);
        let mut path = &path[..];
        loop {
            if self.unchecked_paths.contains(path) {
                return true;
            }
            if path.is_empty() {
                return false;
            }
            path = parent(path);
        }
    }
}

/// Two folders that belong together, or one that has no counterpart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPair {
    pub source: Option<FolderSide>,
    pub target: Option<FolderSide>,
}

impl FolderPair {
    /// Whether both folders hold the same contents and equally many files,
    /// for certain.
    pub fn is_same(&self) -> bool {
        match (&self.source, &self.target) {
            (Some(source), Some(target)) => {
                source.files == target.files
                    && [source, target].iter().all(|side| side.common == side.files && side.unchecked == 0)
            }
            _ => false,
        }
    }
}

/// One folder of a [`FolderPair`], compared with the other one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSide {
    pub path: String,
    /// How many files are directly in it, as far as the rules look at them.
    pub files: usize,
    /// How many of them have their content in the other folder, too.
    pub common: usize,
    /// Those whose content is nowhere on the other side.
    pub missing: Vec<FileId>,
    /// Those whose content is on the other side, but not in the other folder.
    /// They are not missing. [`Comparison::same_content`] says where it is.
    pub elsewhere: Vec<FileId>,
    /// Those that were not found on the other side, but could be there among
    /// what was not checked. They must not be called missing.
    pub unclear: Vec<FileId>,
    /// How many files and folders directly in this one could not be compared.
    pub unchecked: usize,
}

/// A folder that [`Comparison::find_folder`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderHit {
    pub path: String,
    /// How many files are directly in it.
    pub files: usize,
    /// How many files of the folder that was looked for have their content
    /// here. If there are none, the two only have the same name.
    pub common: usize,
    pub same_name: bool,
}

impl Comparison {
    /// The folders of both places, each with its counterpart: the one the user
    /// chose with [`Self::assign`], or the one at the same path, or else the one that holds most of its files, if that is at
    /// least half of them. Several folders can have the same counterpart.
    /// Within a single place there are none.
    pub fn folder_pairs(&self) -> Vec<FolderPair> {
        if !self.two {
            return Vec::new();
        }
        let mut pairs: Vec<(Option<&str>, Option<&str>)> = Vec::new();
        let mut paired = HashSet::new();
        for source in self.folders.at(Side::Source).folders.keys() {
            let target = self.counterpart(Side::Source, source);
            paired.extend(target);
            pairs.push((Some(source), target));
        }
        for target in self.folders.at(Side::Target).folders.keys() {
            if !paired.contains(&target[..]) {
                // One that the user gave to another folder is taken.
                let is_free = |source: &&str| !self.assigned[side_index(Side::Source)].contains_key(*source);
                pairs.push((self.counterpart(Side::Target, target).filter(is_free), Some(target)));
            }
        }
        pairs.into_iter().map(|(source, target)| self.compare_folders(source, target)).collect()
    }

    /// Compares two folders, by their paths, whether they belong together or
    /// not. A folder that was not found is `None` in the result.
    pub fn compare_folders(&self, source: Option<&str>, target: Option<&str>) -> FolderPair {
        FolderPair {
            source: source.and_then(|path| self.folder_side(Side::Source, path, target)),
            target: target.and_then(|path| self.folder_side(Side::Target, path, source)),
        }
    }

    /// Looks for a folder of one side on the other, by its contents, so that
    /// it is found under another name and in another place, too. The best hit
    /// comes first. Folders that only have the same name come last.
    pub fn find_folder(&self, side: Side, path: &str) -> Vec<FolderHit> {
        let there = self.folders.at(side.other());
        let mut common = self.common(side, path);
        let wanted = key(name(path));
        let mut hits: Vec<FolderHit> = there
            .folders
            .iter()
            .map(|(path, folder)| FolderHit {
                path: path.clone(),
                files: folder.files.len(),
                common: common.remove(&path[..]).unwrap_or(0),
                // The top has no name of its own.
                same_name: !wanted.is_empty() && key(name(path)) == wanted,
            })
            .filter(|hit| hit.common > 0 || hit.same_name)
            .collect();
        hits.sort_by(|a, b| b.common.cmp(&a.common).then(a.files.cmp(&b.files)).then_with(|| a.path.cmp(&b.path)));
        hits
    }

    /// Says that two folders belong together, whatever they hold: `path` on this
    /// side and `other` on the other one. Says `false` if one of them was not
    /// found. What was to be transferred from a folder has to be chosen again if
    /// it belongs to another one now.
    #[must_use]
    pub fn assign(&mut self, side: Side, path: &str, other: &str) -> bool {
        let is_known = |side, path| self.folders.at(side).folders.contains_key(path);
        if !is_known(side, path) || !is_known(side.other(), other) {
            return false;
        }
        // The folders these two belonged to so far get another one as well.
        let mut touched = vec![(side, path.to_owned()), (side.other(), other.to_owned())];
        touched.extend(self.assigned[side_index(side)].get(path).map(|before| (side.other(), before.clone())));
        touched.extend(self.assigned[side_index(side.other())].get(other).map(|before| (side, before.clone())));
        let counterparts = |this: &Self| -> Vec<Option<String>> {
            touched.iter().map(|(side, path)| this.counterpart(*side, path).map(str::to_owned)).collect()
        };
        let before = counterparts(self);

        let [here, there] = [side_index(side), side_index(side.other())];
        if let Some(before) = self.assigned[here].insert(path.to_owned(), other.to_owned()) {
            self.assigned[there].remove(&before);
        }
        if let Some(before) = self.assigned[there].insert(other.to_owned(), path.to_owned())
            && before != path
        {
            self.assigned[here].remove(&before);
        }

        let after = counterparts(self);
        for (i, (side, path)) in touched.iter().enumerate() {
            if before[i] != after[i] {
                for id in &self.folders.at(*side).folders[path].files {
                    self.marks.remove(id);
                }
            }
        }
        true
    }

    fn counterpart(&self, side: Side, path: &str) -> Option<&str> {
        if let Some(assigned) = self.assigned[side_index(side)].get(path) {
            return Some(assigned);
        }
        let there = self.folders.at(side.other());
        if let Some(same) = there.at_path(path) {
            return Some(same);
        }
        let files = self.folders.at(side).folders.get(path)?.files.len();
        // Of two that hold equally many of them, the one with less else.
        self.common(side, path)
            .into_iter()
            .filter(|&(_, common)| common * 2 >= files)
            .min_by_key(|&(path, common)| (usize::MAX - common, there.folders[path].files.len(), path))
            .map(|(path, _)| path)
    }

    /// How many files of this folder have their content in which folders on
    /// the other side.
    fn common(&self, side: Side, path: &str) -> HashMap<&str, usize> {
        let mut common = HashMap::new();
        for id in self.folders.at(side).folders.get(path).into_iter().flat_map(|folder| &folder.files) {
            let folders: BTreeSet<&str> =
                self.same_content(side.other(), *id).iter().map(|copy| self.folder_of(*copy)).collect();
            for folder in folders {
                *common.entry(folder).or_default() += 1;
            }
        }
        common
    }

    fn folder_side(&self, side: Side, path: &str, other: Option<&str>) -> Option<FolderSide> {
        let folder = self.folders.at(side).folders.get(path)?;
        let mut result = FolderSide {
            path: path.to_owned(),
            files: folder.files.len(),
            common: 0,
            missing: Vec::new(),
            elsewhere: Vec::new(),
            unclear: Vec::new(),
            unchecked: folder.unchecked,
        };
        // Those without a content are counted in `unchecked`.
        for &id in folder.files.iter().filter(|id| self.files[id.0].content.is_some()) {
            let copies = self.same_content(side.other(), id);
            if copies.iter().any(|&copy| Some(self.folder_of(copy)) == other) {
                result.common += 1;
            } else if !copies.is_empty() {
                result.elsewhere.push(id);
            } else if self.is_missing(id, other) {
                result.missing.push(id);
            } else {
                result.unclear.push(id);
            }
        }
        Some(result)
    }

    /// Whether the content of a file is nowhere on the other side, for certain.
    /// `folder` is where it would belong there.
    pub(super) fn is_missing(&self, id: FileId, folder: Option<&str>) -> bool {
        let file = &self.files[id.0];
        file.content.is_some()
            && self.same_content(file.side.other(), id).is_empty()
            && !self.may_be_unchecked(file.side.other(), id, folder)
    }

    /// Whether a file that was not found on this side could be among what was
    /// not checked there. `folder` is where it would belong.
    fn may_be_unchecked(&self, side: Side, id: FileId, folder: Option<&str>) -> bool {
        let there = self.folders.at(side);
        let entry = &self.files[id.0].entry;
        there.incomplete
            || there.unchecked_sizes.contains(&entry.size)
            || there.unchecked_names.contains(&key(entry.name()))
            || there.may_hide(&entry.path)
            || folder.is_some_and(|folder| there.may_hide(folder))
    }

    /// The files on this side that have the content of the file.
    pub fn same_content(&self, side: Side, id: FileId) -> &[FileId] {
        let content = self.files[id.0].content;
        content.and_then(|content| self.folders.at(side).contents.get(&content)).map_or(&[], |files| files)
    }

    fn folder_of(&self, id: FileId) -> &str {
        parent(&self.files[id.0].entry.path)
    }
}

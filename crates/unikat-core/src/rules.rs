//! What the user decided for a search: what counts as a match, and what
//! happens to the copies.
//!
//! Two files match only if their content is identical. Name and date never
//! matter, and empty files do not count. A rule set narrows down which files
//! are looked at and says which copy goes.
//!
//! Every default is the careful choice, because a rule set saved by an older
//! version gets it for each rule that is new. A value this version does not
//! know is an error, never a default: a rule that is silently replaced could
//! delete on the wrong side.

use serde::{Deserialize, Serialize};

use crate::names::Folders;
use crate::place::Side;
use crate::storage::FileEntry;

/// A named set of rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSet {
    pub name: String,
    #[serde(default)]
    pub files: FileKinds,
    /// Smaller files are left out, in bytes.
    #[serde(default)]
    pub min_size: u64,
    /// Folders that are left out with everything below them, as paths from
    /// the top of the place with `/` between the names.
    #[serde(default)]
    pub excluded: Vec<String>,
    /// Goes through OneDrive folders that others have shared, too.
    #[serde(default)]
    pub shared_folders: bool,
    #[serde(default)]
    pub onedrive_check: OneDriveCheck,
    /// Which copy goes when two places are compared.
    #[serde(default)]
    pub delete_in: DeleteIn,
    /// Which copy stays within a single folder.
    #[serde(default)]
    pub keep: Keep,
    /// Shows what would happen before anything does.
    #[serde(default = "yes")]
    pub dry_run: bool,
}

fn yes() -> bool {
    true
}

impl RuleSet {
    /// A new rule set, with the careful choice everywhere.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            files: FileKinds::default(),
            min_size: 0,
            excluded: Vec::new(),
            shared_folders: false,
            onedrive_check: OneDriveCheck::default(),
            delete_in: DeleteIn::default(),
            keep: Keep::default(),
            dry_run: true,
        }
    }

    /// Whether a file of this name and size is looked at at all. Whether it is
    /// in an [excluded](Self::excluded) folder is up to [`Folders`].
    pub fn includes(&self, name: &str, size: u64) -> bool {
        size > 0 && size >= self.min_size && self.files.include(name)
    }

    /// Which copies of one content stay when two places are compared, as
    /// positions in `copies`; `None` if the user has to decide. The rule is
    /// for what is in both places: where all copies are on one side, it does
    /// not say which of them is the spare one.
    pub fn keep_of_two(&self, copies: &[(Side, &FileEntry)]) -> Option<Vec<usize>> {
        let stays = self.delete_in.side()?.other();
        let keep = positions(copies, |(side, _)| *side == stays);
        (!keep.is_empty() && keep.len() < copies.len()).then_some(keep)
    }

    /// Which copy of one content stays within a single folder, as a position
    /// in `copies`; `None` if the user has to decide.
    pub fn keep_of_one(&self, copies: &[&FileEntry]) -> Option<usize> {
        let dates = || copies.iter().map(|file| file.modified);
        let keep = match &self.keep {
            Keep::Ask => return None,
            Keep::Oldest => positions(copies, |file| Some(file.modified) == dates().min()),
            Keep::Newest => positions(copies, |file| Some(file.modified) == dates().max()),
            Keep::InFolder(folder) => {
                let folder = Folders::new(&[folder]);
                positions(copies, |file| folder.contain(&file.path))
            }
        };
        match keep[..] {
            [one] => Some(one),
            _ => None,
        }
    }
}

fn positions<T>(items: &[T], matches: impl Fn(&T) -> bool) -> Vec<usize> {
    items.iter().enumerate().filter(|(_, item)| matches(item)).map(|(i, _)| i).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKinds {
    #[default]
    All,
    Images,
    ImagesAndVideos,
}

/// The endings of pictures, with the raw formats of cameras.
const IMAGES: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif", "jxl", "psd",
    "psb", "dng", "raw", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2", "raf", "pef", "srw",
    "x3f", "rwl", "3fr", "iiq", "erf", "mrw", "kdc", "dcr",
];

/// The endings of videos. `.ts` is left out, since most such files are code.
const VIDEOS: &[&str] = &[
    "mp4", "m4v", "mov", "avi", "mkv", "webm", "wmv", "mpg", "mpeg", "mts", "m2ts", "3gp", "3g2", "mod", "vob", "flv",
    "ogv",
];

impl FileKinds {
    /// Whether a file of this name is of these kinds. Only the ending counts.
    pub fn include(self, name: &str) -> bool {
        let is_one_of = |endings: &[&str]| {
            name.rsplit_once('.').is_some_and(|(_, ending)| endings.iter().any(|e| ending.eq_ignore_ascii_case(e)))
        };
        match self {
            FileKinds::All => true,
            FileKinds::Images => is_one_of(IMAGES),
            FileKinds::ImagesAndVideos => is_one_of(IMAGES) || is_one_of(VIDEOS),
        }
    }
}

/// How thoroughly files in OneDrive are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OneDriveCheck {
    /// By size and the checksum OneDrive knows, without a download.
    #[default]
    Checksum,
    /// Then also byte by byte, which downloads every match.
    Bytes,
}

/// Which copy goes when two places are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteIn {
    Source,
    Target,
    /// The user decides for every match, left or right.
    #[default]
    Ask,
}

impl DeleteIn {
    /// The side that loses its copy; `None` if the user decides.
    pub fn side(self) -> Option<Side> {
        match self {
            DeleteIn::Source => Some(Side::Source),
            DeleteIn::Target => Some(Side::Target),
            DeleteIn::Ask => None,
        }
    }
}

/// Which copy stays within a single folder. Where the rule does not single
/// out one copy, the user decides.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    Oldest,
    Newest,
    /// The copy in this folder or below it, a path like in
    /// [`RuleSet::excluded`].
    InFolder(String),
    #[default]
    Ask,
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;

    fn file(path: &str, modified: i64) -> FileEntry {
        FileEntry {
            id: path.into(),
            path: path.into(),
            size: 1,
            modified: Timestamp::from_second(modified).unwrap(),
            version: String::new(),
            checksum: None,
        }
    }

    #[test]
    fn files_are_narrowed_down_by_kind_and_size() {
        let mut rules = RuleSet::new("x");
        assert!(rules.includes("notes", 1));
        assert!(!rules.includes("empty.jpg", 0));
        rules.min_size = 100;
        assert!(rules.includes("a.jpg", 100) && !rules.includes("a.jpg", 99));
        rules.files = FileKinds::Images;
        assert!(rules.includes("A.JPG", 100) && !rules.includes("a.mov", 100) && !rules.includes("jpg", 100));
        rules.files = FileKinds::ImagesAndVideos;
        assert!(rules.includes("a.heic", 100) && rules.includes("a.MOV", 100) && !rules.includes("a.pdf", 100));
    }

    #[test]
    fn of_two_places_one_side_loses_its_copies() {
        let (a, b) = (file("a", 0), file("b", 0));
        let (source, target) = ((Side::Source, &a), (Side::Target, &b));
        let mut rules = RuleSet::new("x");
        assert_eq!(rules.keep_of_two(&[source, target]), None);
        rules.delete_in = DeleteIn::Source;
        assert_eq!(rules.keep_of_two(&[source, target]), Some(vec![1]));
        assert_eq!(rules.keep_of_two(&[source, target, source, target]), Some(vec![1, 3]));
        rules.delete_in = DeleteIn::Target;
        assert_eq!(rules.keep_of_two(&[source, target]), Some(vec![0]));
        // On one side only, there is no rule. Above all, not all of them go.
        for side in [source, target] {
            for delete_in in [DeleteIn::Source, DeleteIn::Target] {
                rules.delete_in = delete_in;
                assert_eq!(rules.keep_of_two(&[side, side]), None);
            }
        }
    }

    #[test]
    fn within_a_folder_one_copy_stays_or_the_user_decides() {
        let (old, new, same) = (file("Album/a", 1), file("Handy/a", 2), file("album/b", 2));
        let mut rules = RuleSet::new("x");
        assert_eq!(rules.keep_of_one(&[&old, &new]), None);
        rules.keep = Keep::Oldest;
        assert_eq!(rules.keep_of_one(&[&new, &old, &same]), Some(1));
        assert_eq!(rules.keep_of_one(&[&new, &same]), None);
        rules.keep = Keep::Newest;
        assert_eq!(rules.keep_of_one(&[&old, &new]), Some(1));
        assert_eq!(rules.keep_of_one(&[&old, &new, &same]), None);
        rules.keep = Keep::InFolder("Album".into());
        assert_eq!(rules.keep_of_one(&[&new, &old]), Some(1));
        assert_eq!(rules.keep_of_one(&[&new, &old, &same]), None);
        assert_eq!(rules.keep_of_one(&[&new, &new]), None);
    }

    #[test]
    fn a_new_rule_set_deletes_nothing_by_itself() {
        let rules = RuleSet::new("Fotos");
        assert!(rules.dry_run);
        assert_eq!(rules.delete_in.side(), None);
        assert_eq!(rules.keep, Keep::Ask);
        assert!(!rules.shared_folders);
        assert_eq!(rules.onedrive_check, OneDriveCheck::Checksum);
    }

    #[test]
    fn missing_rules_get_the_careful_choice() {
        let read: RuleSet = serde_json::from_str(r#"{"name": "Fotos"}"#).unwrap();
        assert_eq!(read, RuleSet::new("Fotos"));
    }

    #[test]
    fn an_unknown_choice_is_an_error_and_no_default() {
        for text in
            [r#"{"name": "x", "delete_in": "both"}"#, r#"{"name": "x", "keep": "largest"}"#, r#"{"delete_in": "ask"}"#]
        {
            assert!(serde_json::from_str::<RuleSet>(text).is_err(), "{text}");
        }
    }

    #[test]
    fn rules_survive_saving() {
        let rules = RuleSet {
            files: FileKinds::ImagesAndVideos,
            min_size: 100_000,
            excluded: vec!["Bilder/Bildschirmfotos".into()],
            shared_folders: true,
            onedrive_check: OneDriveCheck::Bytes,
            delete_in: DeleteIn::Target,
            keep: Keep::InFolder("Bilder/Album".into()),
            dry_run: false,
            ..RuleSet::new("Fotos aufräumen")
        };
        let text = serde_json::to_string(&rules).unwrap();
        assert_eq!(serde_json::from_str::<RuleSet>(&text).unwrap(), rules);
    }
}

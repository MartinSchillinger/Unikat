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

use crate::place::Side;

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKinds {
    #[default]
    All,
    Images,
    ImagesAndVideos,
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
    use super::*;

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

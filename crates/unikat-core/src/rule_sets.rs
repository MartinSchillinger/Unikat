//! The rule sets the user saved, in `rule_sets.json` in the data folder.
//!
//! A rule set goes by its name, so no two have the same one. Whoever changes
//! or deletes one says how they last saw it. If it is another one by then,
//! for example because a second Unikat changed it, it stays as it is.
//!
//! A rule set this version does not fully understand is listed as
//! [`Unreadable`] and stays in the file untouched. Using it without the rule
//! that is not understood could delete more than the user wanted.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::file;
use crate::rules::{Keep, RuleSet};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The file is not what Unikat wrote. It was left alone.
    #[error("the file with the rule sets is damaged: {0}")]
    Damaged(String),
    #[error("a rule set needs a name")]
    NoName,
    #[error("there is another rule set called {0}")]
    NameTaken(String),
    /// [`Keep::InFolder`] without a folder.
    #[error("the folder whose copy stays is missing")]
    NoFolder,
    /// It was changed or deleted since it was read. Nothing was saved.
    #[error("the rule set {0} was changed meanwhile")]
    Changed(String),
}

/// A rule set that is in the file but cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub name: String,
    pub details: String,
}

/// What is in the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saved {
    /// By name.
    pub rule_sets: Vec<RuleSet>,
    pub unreadable: Vec<Unreadable>,
}

const KEY: &str = "rule_sets";

/// The file with the rule sets.
#[derive(Debug, Clone)]
pub struct RuleSetFile {
    path: PathBuf,
}

impl RuleSetFile {
    /// The file in Unikat's data folder. Touches nothing yet.
    pub fn in_folder(folder: &Path) -> Self {
        Self { path: folder.join("rule_sets.json") }
    }

    /// Reads the file. Without one there are no rule sets yet.
    pub fn read(&self) -> Result<Saved, Error> {
        let mut saved = Saved::default();
        for entry in entries(&self.read_all()?) {
            match understand(entry) {
                Ok(rules) => saved.rule_sets.push(rules),
                Err(details) => saved.unreadable.push(Unreadable { name: name(entry).to_owned(), details }),
            }
        }
        saved.rule_sets.sort_by_key(|rules| rules.name.to_lowercase());
        Ok(saved)
    }

    /// Saves a rule set: a new one, or the one that was last seen as `seen`,
    /// which may get another name.
    pub fn save(&self, seen: Option<&RuleSet>, rules: &RuleSet) -> Result<(), Error> {
        check(rules)?;
        self.change(|entries| {
            let place = seen.map(|seen| find(entries, seen)).transpose()?;
            let taken = |(at, entry): (usize, &Value)| Some(at) != place && same_name(name(entry), &rules.name);
            if entries.iter().enumerate().any(taken) {
                return Err(Error::NameTaken(rules.name.clone()));
            }
            let entry = serde_json::to_value(rules).map_err(io::Error::from)?;
            match place {
                Some(at) => entries[at] = entry,
                None => entries.push(entry),
            }
            Ok(())
        })
    }

    /// Deletes the rule set that was last seen like this.
    pub fn delete(&self, seen: &RuleSet) -> Result<(), Error> {
        self.change(|entries| {
            let at = find(entries, seen)?;
            entries.remove(at);
            Ok(())
        })
    }

    /// Moves a damaged file out of the way, so that rule sets can be saved
    /// again, and returns where it is now.
    pub fn move_aside(&self) -> io::Result<PathBuf> {
        file::move_aside(&self.path)
    }

    /// Everything in the file, with what this version does not know.
    fn read_all(&self) -> Result<Map<String, Value>, Error> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
            Err(error) => return Err(error.into()),
        };
        let all: Map<String, Value> =
            serde_json::from_slice(&bytes).map_err(|error| Error::Damaged(error.to_string()))?;
        match all.get(KEY) {
            Some(Value::Array(_)) => Ok(all),
            _ => Err(Error::Damaged(format!("no list called {KEY}"))),
        }
    }

    fn change(&self, change: impl FnOnce(&mut Vec<Value>) -> Result<(), Error>) -> Result<(), Error> {
        let mut all = self.read_all()?;
        let Value::Array(entries) = all.entry(KEY).or_insert_with(|| json!([])) else {
            return Err(Error::Damaged(format!("{KEY} is no list")));
        };
        change(entries)?;
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut text = serde_json::to_string_pretty(&all).map_err(io::Error::from)?;
        text.push('\n');
        Ok(file::replace(&self.path, text.as_bytes())?)
    }
}

/// Whether a rule set can be saved as it is.
pub fn check(rules: &RuleSet) -> Result<(), Error> {
    if rules.name.trim().is_empty() {
        return Err(Error::NoName);
    }
    match &rules.keep {
        Keep::InFolder(folder) if folder.is_empty() => Err(Error::NoFolder),
        _ => Ok(()),
    }
}

fn entries(all: &Map<String, Value>) -> &[Value] {
    all.get(KEY).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn name(entry: &Value) -> &str {
    entry.get("name").and_then(Value::as_str).unwrap_or_default()
}

/// Names that differ only in case are too easy to mix up.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Reads a rule set, or says what this version does not understand in it.
fn understand(entry: &Value) -> Result<RuleSet, String> {
    let rules: RuleSet = serde_json::from_value(entry.clone()).map_err(|error| error.to_string())?;
    check(&rules).map_err(|error| error.to_string())?;
    // Rules of a later version would otherwise be dropped silently.
    let known = serde_json::to_value(&rules).map_err(|error| error.to_string())?;
    let unknown = entry.as_object().and_then(|entry| entry.keys().find(|key| known.get(key.as_str()).is_none()));
    match unknown {
        Some(key) => Err(format!("unknown rule `{key}`")),
        None => Ok(rules),
    }
}

/// Where the rule set is that was last seen like this.
fn find(entries: &[Value], seen: &RuleSet) -> Result<usize, Error> {
    entries
        .iter()
        .position(|entry| understand(entry).is_ok_and(|rules| rules == *seen))
        .ok_or_else(|| Error::Changed(seen.name.clone()))
}

/// A folder the user typed for [`RuleSet::excluded`] or [`Keep::InFolder`],
/// in the form it is saved in. `None` if it does not say which folder below
/// the searched one is meant: it is empty, starts at the top of a disk, or
/// leads out of it with `..`.
pub fn typed_folder(text: &str) -> Option<String> {
    let text = if cfg!(windows) { text.replace('\\', "/") } else { text.to_owned() };
    let text = text.trim();
    let from_the_top = text.starts_with('/') || (cfg!(windows) && text.contains(':'));
    let names: Vec<&str> = text.split('/').filter(|name| !name.is_empty() && *name != ".").collect();
    (!from_the_top && !names.is_empty() && !names.contains(&"..")).then(|| names.join("/"))
}

/// The same for a folder on this computer that was picked below `top`.
pub fn picked_folder(top: &Path, folder: &Path) -> Option<String> {
    let below = folder.strip_prefix(top).ok()?;
    let names = below.components().map(|part| match part {
        std::path::Component::Normal(name) => name.to_str(),
        _ => None,
    });
    let names: Vec<&str> = names.collect::<Option<_>>()?;
    (!names.is_empty()).then(|| names.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::DeleteIn;

    fn file() -> (tempfile::TempDir, RuleSetFile) {
        let dir = tempfile::tempdir().unwrap();
        let file = RuleSetFile::in_folder(&dir.path().join("not there yet"));
        (dir, file)
    }

    fn write(file: &RuleSetFile, content: &str) {
        std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
        std::fs::write(&file.path, content).unwrap();
    }

    fn names(file: &RuleSetFile) -> Vec<String> {
        file.read().unwrap().rule_sets.into_iter().map(|rules| rules.name).collect()
    }

    #[test]
    fn rule_sets_are_saved_changed_renamed_and_deleted() {
        let (dir, file) = file();
        assert_eq!(file.read().unwrap(), Saved::default());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "reading changes nothing");
        let photos = RuleSet::new("Fotos");
        file.save(None, &photos).unwrap();
        file.save(None, &RuleSet::new("downloads")).unwrap();
        assert_eq!(names(&file), ["downloads", "Fotos"]);
        let changed = RuleSet { delete_in: DeleteIn::Source, name: "Bilder".into(), ..photos.clone() };
        file.save(Some(&photos), &changed).unwrap();
        assert_eq!(file.read().unwrap().rule_sets[0], changed);
        file.delete(&changed).unwrap();
        assert_eq!(names(&file), ["downloads"]);
    }

    #[test]
    fn a_rule_set_that_changed_meanwhile_is_left_alone() {
        let (_dir, file) = file();
        let seen = RuleSet::new("Fotos");
        file.save(None, &seen).unwrap();
        // Another Unikat changes it.
        let other = RuleSet { delete_in: DeleteIn::Target, ..seen.clone() };
        file.save(Some(&seen), &other).unwrap();
        let mine = RuleSet { delete_in: DeleteIn::Source, ..seen.clone() };
        assert!(matches!(file.save(Some(&seen), &mine), Err(Error::Changed(_))));
        assert!(matches!(file.delete(&seen), Err(Error::Changed(_))));
        assert_eq!(file.read().unwrap().rule_sets, std::slice::from_ref(&other));
        // Or deletes it: then it does not come back unasked.
        file.delete(&other).unwrap();
        assert!(matches!(file.save(Some(&other), &mine), Err(Error::Changed(_))));
        assert_eq!(names(&file), [""; 0]);
    }

    #[test]
    fn no_rule_set_replaces_another_of_the_same_name() {
        let (_dir, file) = file();
        let (photos, music) = (RuleSet::new("Fotos"), RuleSet::new("Musik"));
        file.save(None, &photos).unwrap();
        file.save(None, &music).unwrap();
        let taken = RuleSet { dry_run: false, ..RuleSet::new("fotos ") };
        assert!(matches!(file.save(None, &taken), Err(Error::NameTaken(_))));
        assert!(matches!(file.save(Some(&music), &taken), Err(Error::NameTaken(_))));
        assert_eq!(file.read().unwrap().rule_sets, [photos.clone(), music]);
        file.save(Some(&photos), &taken).unwrap(); // its own name is not taken
    }

    #[test]
    fn a_rule_set_needs_a_name_and_the_folder_it_speaks_of() {
        let (_dir, file) = file();
        assert!(matches!(file.save(None, &RuleSet::new(" ")), Err(Error::NoName)));
        let rules = RuleSet { keep: Keep::InFolder(String::new()), ..RuleSet::new("Fotos") };
        assert!(matches!(file.save(None, &rules), Err(Error::NoFolder)));
        assert_eq!(file.read().unwrap(), Saved::default());
    }

    #[test]
    fn what_a_later_version_wrote_is_reported_and_stays() {
        let (_dir, file) = file();
        let later = r#"{"rule_sets": [
            {"name": "Neu", "max_size": 5},
            {"name": "Anders", "delete_in": "both"},
            {"name": "Fotos"}
        ], "format": 2}"#;
        write(&file, later);
        let saved = file.read().unwrap();
        assert_eq!(saved.rule_sets, [RuleSet::new("Fotos")]);
        let unreadable: Vec<_> = saved.unreadable.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(unreadable, ["Neu", "Anders"]);
        assert!(matches!(file.save(None, &RuleSet::new("neu")), Err(Error::NameTaken(_))));
        file.delete(&RuleSet::new("Fotos")).unwrap();
        let all: Value = serde_json::from_slice(&std::fs::read(&file.path).unwrap()).unwrap();
        let kept = json!([{"name": "Neu", "max_size": 5}, {"name": "Anders", "delete_in": "both"}]);
        assert_eq!(all, json!({"rule_sets": kept, "format": 2}));
    }

    #[test]
    fn a_damaged_file_is_not_replaced() {
        for content in ["", "{", "[]", "{}", r#"{"rule_sets": 1}"#] {
            let (_dir, file) = file();
            write(&file, content);
            assert!(matches!(file.read(), Err(Error::Damaged(_))), "{content}");
            assert!(matches!(file.save(None, &RuleSet::new("Fotos")), Err(Error::Damaged(_))));
            let kept = file.move_aside().unwrap();
            assert_eq!(std::fs::read_to_string(kept).unwrap(), content);
            file.save(None, &RuleSet::new("Fotos")).unwrap();
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_no_empty_list() {
        let (_dir, file) = file();
        std::fs::create_dir_all(&file.path).unwrap(); // a folder is in the way
        assert!(matches!(file.read(), Err(Error::Io(_))));
        assert!(matches!(file.save(None, &RuleSet::new("Fotos")), Err(Error::Io(_))));
    }

    #[test]
    fn typed_folders_are_below_the_searched_one() {
        for (typed, saved) in [
            ("Bilder/Album", Some("Bilder/Album")),
            (" Bilder//Album/ ", Some("Bilder/Album")),
            ("./Bilder", Some("Bilder")),
            ("Bilder..alt", Some("Bilder..alt")),
            ("", None),
            ("  ", None),
            (".", None),
            ("/", None),
            ("/home/ada/Bilder", None),
            ("../Bilder", None),
            ("Bilder/../..", None),
        ] {
            assert_eq!(typed_folder(typed).as_deref(), saved, "{typed:?}");
        }
        if cfg!(windows) {
            assert_eq!(typed_folder(r"Bilder\Album").as_deref(), Some("Bilder/Album"));
            assert_eq!(typed_folder(r"C:\Bilder"), None);
        }
    }

    #[test]
    fn picked_folders_are_below_the_searched_one() {
        let top = Path::new("/home/ada");
        assert_eq!(picked_folder(top, Path::new("/home/ada/Bilder/Album")).as_deref(), Some("Bilder/Album"));
        assert_eq!(picked_folder(top, top), None, "leaving out everything finds nothing");
        assert_eq!(picked_folder(top, Path::new("/home/bob/Bilder")), None);
    }
}

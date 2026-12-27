//! What the user chose in the app, all in `settings.json` in the data
//! folder: one object ("section") for each group of settings.
//!
//! The file is never written in place. Unikat writes a new one next to it
//! and then lets that take its name, so a crash leaves either the old
//! choices or the new ones, never an empty or half written file. Sections
//! and values this version does not know stay as they are.

use std::cell::RefCell;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::{App, Global};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::i18n::t_args;
use crate::toast;

/// A group of settings that is kept in the file. It is a global while
/// Unikat runs.
pub trait Setting: Global + Clone + Default {
    /// Its name in the file.
    const SECTION: &'static str;

    /// Reads the saved choices; what is missing or unknown keeps its default.
    fn read(section: &Section) -> Self;

    fn write(&self, section: &mut Section);
}

/// The values of one group of settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section(Map<String, Value>);

impl Section {
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.0.insert(key.to_owned(), value.into());
    }

    /// The value in the form `T` is saved in. An error means that there is
    /// one in another form.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<Result<T, serde_json::Error>> {
        self.0.get(key).map(|value| T::deserialize(value))
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }
}

/// Why the saved choices are not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The file is no settings file any more; it was moved to this path.
    Damaged(PathBuf),
    /// The file is there but cannot be read, for this reason. It is left
    /// alone, so nothing can be saved either.
    Unreadable(String),
}

#[derive(Debug, Default)]
struct Contents {
    /// `None` keeps the choices only as long as Unikat runs, for tests.
    path: Option<PathBuf>,
    all: Map<String, Value>,
    error: Option<ReadError>,
}

/// The settings file. Clones are the same file.
#[derive(Debug, Clone, Default)]
pub struct SettingsFile(Rc<RefCell<Contents>>);

impl Global for SettingsFile {}

impl SettingsFile {
    pub fn default_path() -> PathBuf {
        unikat_core::paths::data_dir().join("settings.json")
    }

    /// Reads the file. Changes nothing on disk; that is up to
    /// [`Self::settle`].
    pub fn open(path: PathBuf) -> Self {
        let mut contents = Contents::default();
        match read(&path) {
            Ok(all) => contents.all = all.unwrap_or_default(),
            Err(error) => contents.error = Some(error),
        }
        contents.path = Some(path);
        Self(Rc::new(RefCell::new(contents)))
    }

    /// Moves a damaged file out of the way, so that choices can be saved
    /// again. Returns what the user has to know.
    pub fn settle(&self) -> Option<Problem> {
        let mut contents = self.0.borrow_mut();
        let path = contents.path.clone()?;
        match contents.error.take()? {
            ReadError::Damaged(details) => {
                tracing::warn!(%details, "the settings file is damaged");
                Some(match move_aside(&path) {
                    Ok(kept) => Problem::Damaged(kept),
                    Err(error) => Problem::Unreadable(error.to_string()),
                })
            }
            ReadError::Io(error) => {
                tracing::warn!(%error, "could not read the settings");
                Some(Problem::Unreadable(error.to_string()))
            }
        }
    }

    pub fn load<T: Setting>(&self) -> T {
        T::read(&self.section(T::SECTION))
    }

    pub(crate) fn section(&self, name: &str) -> Section {
        match self.0.borrow().all.get(name) {
            Some(Value::Object(values)) => Section(values.clone()),
            _ => Section::default(),
        }
    }

    /// Saves the values `write` sets in a section. The rest of the file
    /// stays as it is on disk, also what another Unikat wrote meanwhile. A
    /// file that cannot be read is not replaced.
    pub(crate) fn save(&self, name: &str, write: impl FnOnce(&mut Section)) -> io::Result<()> {
        let mut contents = self.0.borrow_mut();
        let mut values = Section::default();
        write(&mut values);
        merge(&mut contents.all, name, values.clone());
        let Some(path) = contents.path.clone() else { return Ok(()) };
        if let Some(mut on_disk) = read(&path)? {
            merge(&mut on_disk, name, values);
            contents.all = on_disk;
        }
        write_all(&path, &contents.all)
    }
}

fn merge(all: &mut Map<String, Value>, name: &str, values: Section) {
    match all.get_mut(name) {
        Some(Value::Object(section)) => section.extend(values.0),
        _ => {
            all.insert(name.to_owned(), Value::Object(values.0));
        }
    }
}

#[derive(Debug)]
enum ReadError {
    Damaged(String),
    Io(io::Error),
}

impl From<ReadError> for io::Error {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Damaged(details) => io::Error::new(io::ErrorKind::InvalidData, details),
            ReadError::Io(error) => error,
        }
    }
}

/// Everything in the file; `None` if there is no file.
fn read(path: &Path) -> Result<Option<Map<String, Value>>, ReadError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ReadError::Io(error)),
    };
    serde_json::from_slice(&bytes).map(Some).map_err(|error| ReadError::Damaged(error.to_string()))
}

fn write_all(path: &Path, all: &Map<String, Value>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string_pretty(all)?;
    text.push('\n');
    write_safely(path, text.as_bytes())
}

/// Replaces a file as a whole: whatever happens meanwhile, the path has
/// either the old content or all of the new one.
fn write_safely(path: &Path, content: &[u8]) -> io::Result<()> {
    // Where the user put a link, the file it points to is replaced.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let mut part = path.clone().into_os_string();
    part.push(format!(".{}.part", std::process::id()));
    let part = PathBuf::from(part);
    let written = std::fs::File::create(&part)
        .and_then(|mut file| file.write_all(content).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&part, &path));
    if written.is_err() {
        std::fs::remove_file(&part).ok(); // the error that matters is the first one
    }
    written
}

/// Gives a damaged file another name, one that is not taken, and returns it.
fn move_aside(path: &Path) -> io::Result<PathBuf> {
    let free = (1..)
        .map(|n| {
            path.with_file_name(if n == 1 {
                "settings.damaged.json".into()
            } else {
                format!("settings.damaged-{n}.json")
            })
        })
        .find(|candidate| !candidate.exists())
        .expect("some number is free");
    std::fs::rename(path, &free)?;
    Ok(free)
}

/// The current choices of a group.
pub fn get<T: Setting>(cx: &App) -> T {
    cx.try_global::<T>().cloned().unwrap_or_default()
}

/// Changes choices and remembers them. Returns whether they are saved, see
/// [`save`].
pub fn update<T: Setting>(cx: &mut App, change: impl FnOnce(&mut T)) -> bool {
    let mut setting = get::<T>(cx);
    change(&mut setting);
    cx.set_global(setting);
    save::<T>(cx)
}

/// Saves the current choices of a group. If that fails, they still hold
/// until Unikat quits, the user hears about it, and this returns `false`.
pub fn save<T: Setting>(cx: &mut App) -> bool {
    let (Some(file), Some(setting)) = (cx.try_global::<SettingsFile>().cloned(), cx.try_global::<T>().cloned()) else {
        return true; // nothing is kept, as in tests
    };
    let saved = file.save(T::SECTION, |section| setting.write(section));
    if let Err(error) = &saved {
        toast::error(t_args(cx, "settings-not-saved", &[("details", &error.to_string())]), cx);
    }
    saved.is_ok()
}

/// Says that the saved choices are not there. Needs a window to show it in.
pub fn report(problem: &Problem, cx: &mut App) {
    let text = match problem {
        Problem::Damaged(kept) => {
            t_args(cx, "settings-damaged", &[("file", &kept.file_name().unwrap_or_default().to_string_lossy())])
        }
        Problem::Unreadable(details) => t_args(cx, "settings-unreadable", &[("details", details)]),
    };
    toast::error(text, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Appearance, AppearanceSetting};

    fn save(file: &SettingsFile, appearance: Appearance) -> io::Result<()> {
        file.save(AppearanceSetting::SECTION, |section| AppearanceSetting { appearance }.write(section))
    }

    fn load(path: &Path) -> Appearance {
        SettingsFile::open(path.to_owned()).load::<AppearanceSetting>().appearance
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn choices_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("not there yet");
        let path = folder.join("settings.json");
        let file = SettingsFile::open(path.clone());
        assert_eq!(file.settle(), None);
        assert!(!folder.exists(), "opening changes nothing");
        save(&file, Appearance::Dark).unwrap();
        assert_eq!(load(&path), Appearance::Dark);
        assert_eq!(names(&folder), ["settings.json"], "nothing is left behind");
    }

    #[test]
    fn what_this_version_does_not_know_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let file = SettingsFile::open(path.clone());
        // Another Unikat writes meanwhile.
        std::fs::write(&path, r#"{"appearance": {"mode": "light", "accent": 3}, "later": [1]}"#).unwrap();
        save(&file, Appearance::Dark).unwrap();
        let all = Value::Object(read(&path).unwrap().unwrap());
        assert_eq!(all, serde_json::json!({"appearance": {"mode": "dark", "accent": 3}, "later": [1]}));
    }

    #[test]
    fn a_damaged_file_is_kept_and_the_user_hears_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for (content, name) in [("", "settings.damaged.json"), ("{\"appearance\": {", "settings.damaged-2.json")] {
            std::fs::write(&path, content).unwrap();
            let file = SettingsFile::open(path.clone());
            assert!(save(&file, Appearance::Dark).is_err(), "not replaced before it is moved");
            let kept = dir.path().join(name);
            assert_eq!(file.settle(), Some(Problem::Damaged(kept.clone())));
            assert_eq!(std::fs::read_to_string(kept).unwrap(), content);
            save(&file, Appearance::Dark).unwrap();
            assert_eq!(load(&path), Appearance::Dark);
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        // A folder is in the way of the file.
        let file = SettingsFile::open(dir.path().to_path_buf());
        assert!(matches!(file.settle(), Some(Problem::Unreadable(_))));
        assert!(save(&file, Appearance::Dark).is_err());
        assert!(dir.path().is_dir());
    }

    #[test]
    fn a_failed_write_keeps_the_old_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        write_safely(&path, b"old").unwrap();
        // The new file cannot be written: a folder has its name.
        let part = dir.path().join(format!("settings.json.{}.part", std::process::id()));
        std::fs::create_dir(&part).unwrap();
        assert!(write_safely(&path, b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let (link, target) = (dir.path().join("settings.json"), dir.path().join("dotfiles.json"));
        std::fs::write(&target, "{}").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        save(&SettingsFile::open(link.clone()), Appearance::Dark).unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert!(std::fs::read_to_string(target).unwrap().contains("dark"));
    }
}

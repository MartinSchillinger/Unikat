//! The saved rule sets, the same everywhere in the app.
//!
//! Views read them here and follow changes with
//! `cx.observe_global::<RuleLibrary>`.

use std::path::Path;

use gpui_kit::{App, Global, SharedString};
use unikat_core::rule_sets::{self, RuleSetFile, Saved};
use unikat_core::rules::RuleSet;

use crate::i18n::{t, t_args};
use crate::settings_file::SettingsFile;
use crate::toast;

#[derive(Default)]
pub struct RuleLibrary {
    /// `None` keeps nothing, for tests.
    file: Option<RuleSetFile>,
    saved: Saved,
    /// Why the rule sets are not here, though there may be some.
    problem: Option<rule_sets::Error>,
}

impl Global for RuleLibrary {}

impl RuleLibrary {
    fn read(&mut self) {
        let Some(file) = &self.file else { return };
        match file.read() {
            Ok(saved) => (self.saved, self.problem) = (saved, None),
            Err(error) => {
                tracing::warn!(%error, "could not read the rule sets");
                (self.saved, self.problem) = (Saved::default(), Some(error));
            }
        }
    }
}

/// Reads the rule sets, which are next to the settings. Changes nothing on
/// disk; that is up to [`settle`].
pub fn init(settings: &SettingsFile, cx: &mut App) {
    let file = settings.folder().map(|folder| RuleSetFile::in_folder(&folder));
    let mut library = RuleLibrary { file, ..RuleLibrary::default() };
    library.read();
    cx.set_global(library);
}

/// Moves a damaged file out of the way, so that rule sets can be saved
/// again, and tells the user what is wrong. Needs a window to show it in.
pub fn settle(cx: &mut App) {
    let library = cx.global_mut::<RuleLibrary>();
    let text = match (&library.problem, &library.file) {
        (None, _) | (_, None) => return,
        (Some(rule_sets::Error::Damaged(_)), Some(file)) => match file.move_aside() {
            Ok(kept) => {
                library.read();
                damaged(&kept, cx)
            }
            Err(error) => t_args(cx, "rules-unreadable", &[("details", &error.to_string())]),
        },
        (Some(error), _) => {
            let details = error.to_string();
            t_args(cx, "rules-unreadable", &[("details", &details)])
        }
    };
    toast::error(text, cx);
}

fn damaged(kept: &Path, cx: &App) -> SharedString {
    t_args(cx, "rules-damaged", &[("file", &kept.file_name().unwrap_or_default().to_string_lossy())])
}

/// The rule sets that can be used, by name.
pub fn list(cx: &App) -> &[RuleSet] {
    &cx.global::<RuleLibrary>().saved.rule_sets
}

/// What is missing in [`list`] and why, for the user.
pub fn notices(cx: &App) -> Vec<SharedString> {
    let library = cx.global::<RuleLibrary>();
    let problem =
        library.problem.iter().map(|error| t_args(cx, "rules-unreadable", &[("details", &error.to_string())]));
    let unreadable = library
        .saved
        .unreadable
        .iter()
        .map(|entry| t_args(cx, "rules-one-unreadable", &[("name", &entry.name), ("details", &entry.details)]));
    problem.chain(unreadable).collect()
}

/// Reads the file again, for what another Unikat changed.
pub fn reload(cx: &mut App) {
    cx.global_mut::<RuleLibrary>().read();
}

/// Saves a rule set, see [`RuleSetFile::save`]. If that fails, returns what
/// the user has to know.
pub fn save(seen: Option<&RuleSet>, rules: &RuleSet, cx: &mut App) -> Result<(), SharedString> {
    change(cx, |file| file.save(seen, rules))
}

/// Deletes a rule set, see [`RuleSetFile::delete`].
pub fn delete(seen: &RuleSet, cx: &mut App) -> Result<(), SharedString> {
    change(cx, |file| file.delete(seen))
}

fn change(cx: &mut App, work: impl FnOnce(&RuleSetFile) -> Result<(), rule_sets::Error>) -> Result<(), SharedString> {
    let library = cx.global_mut::<RuleLibrary>();
    let result = match &library.file {
        Some(file) => work(file),
        None => Err(std::io::Error::from(std::io::ErrorKind::NotFound).into()),
    };
    // Also after a failure: what is in the file may be the reason for it.
    library.read();
    result.map_err(|error| {
        tracing::warn!(%error, "a rule set was not changed");
        explain(&error, cx)
    })
}

/// Why a rule set was not saved or deleted.
pub fn explain(error: &rule_sets::Error, cx: &App) -> SharedString {
    use rule_sets::Error;
    match error {
        Error::NoName => t(cx, "rules-no-name"),
        Error::NameTaken(name) => t_args(cx, "rules-name-taken", &[("name", name)]),
        Error::NoFolder => t(cx, "keep-folder-missing"),
        Error::Changed(name) => t_args(cx, "rules-changed", &[("name", name)]),
        Error::Io(_) | Error::Damaged(_) => t_args(cx, "rules-not-saved", &[("details", &error.to_string())]),
    }
}

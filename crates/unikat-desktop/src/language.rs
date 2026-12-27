//! The language Unikat speaks: that of the system, or one the user picked
//! in the settings.

use gpui_kit::{App, Global};

use crate::i18n::{self, I18n, LANGUAGES, Language};
use crate::settings_file::{self, Section, Setting, SettingsFile};

/// What the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguageChoice {
    /// The language of the system, or English if Unikat does not have it.
    #[default]
    System,
    Fixed(&'static Language),
}

impl LanguageChoice {
    /// Every choice, in the order the settings show them.
    pub fn all() -> impl Iterator<Item = Self> {
        std::iter::once(Self::System).chain(LANGUAGES.iter().map(Self::Fixed))
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Fixed(language) => language.id,
        }
    }

    /// Anything unknown means the system's language, for example a language
    /// that only a newer Unikat has.
    pub fn parse(text: &str) -> Self {
        i18n::find_language(text.trim()).map_or(Self::System, Self::Fixed)
    }

    fn translations(self) -> I18n {
        match self {
            Self::System => I18n::from_system(),
            Self::Fixed(language) => I18n::new(language.id),
        }
    }
}

/// The choice as it is saved.
#[derive(Debug, Clone, Default)]
pub struct LanguageSettings {
    pub choice: LanguageChoice,
}

impl Global for LanguageSettings {}

impl Setting for LanguageSettings {
    const SECTION: &'static str = "language";

    fn read(section: &Section) -> Self {
        Self { choice: section.text("language").map(LanguageChoice::parse).unwrap_or_default() }
    }

    fn write(&self, section: &mut Section) {
        section.set("language", self.choice.as_str());
    }
}

/// Speaks the language of a choice from now on. The parts Unikat does not
/// draw itself, such as the context menu of text fields, follow as far as
/// their library is translated, and are English otherwise.
fn speak(choice: LanguageChoice, cx: &mut App) {
    let translations = choice.translations();
    gpui_kit::component::set_locale(translations.language());
    cx.set_global(translations);
}

/// Reads the saved choice and speaks that language from now on.
pub fn init(file: &SettingsFile, cx: &mut App) {
    let settings = file.load::<LanguageSettings>();
    speak(settings.choice, cx);
    cx.set_global(settings);
}

/// The current choice.
pub fn language_choice(cx: &App) -> LanguageChoice {
    settings_file::get::<LanguageSettings>(cx).choice
}

/// Switches all of Unikat to another language at once, and remembers it.
pub fn set_language(choice: LanguageChoice, cx: &mut App) {
    speak(choice, cx);
    settings_file::update::<LanguageSettings>(cx, |settings| settings.choice = choice);
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_round_trip_and_unknown_ones_follow_the_system() {
        for choice in LanguageChoice::all() {
            assert_eq!(LanguageChoice::parse(choice.as_str()), choice);
        }
        assert_eq!(LanguageChoice::parse("en\n").as_str(), "en");
        assert_eq!(LanguageChoice::parse(""), LanguageChoice::System);
        assert_eq!(LanguageChoice::parse("tlh"), LanguageChoice::System, "a language only a newer Unikat has");
    }
}

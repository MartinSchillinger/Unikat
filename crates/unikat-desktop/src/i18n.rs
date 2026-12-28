//! Translations with Project Fluent. Every user-visible text goes through
//! [`I18n::t`]; nothing is hard-coded in the views.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use gpui_kit::component::input::InputState;
use gpui_kit::{Context, Window};
use unic_langid::LanguageIdentifier;

use crate::format::{Style, grouped};

/// A language Unikat is translated into.
#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    /// The language subtag, such as `de`.
    pub id: &'static str,
    /// What the language calls itself, so that everyone finds their own.
    pub name: &'static str,
    /// The Fluent source.
    source: &'static str,
}

/// The languages Unikat ships, by the name they call themselves.
pub const LANGUAGES: &[Language] = &[
    Language { id: "de", name: "Deutsch", source: include_str!("../locales/de/unikat.ftl") },
    Language { id: "en", name: "English", source: include_str!("../locales/en/unikat.ftl") },
];

/// Used when the system language is not translated.
pub const FALLBACK: &str = "en";

pub struct I18n {
    language: &'static Language,
    bundle: FluentBundle<FluentResource>,
    fallback: FluentBundle<FluentResource>,
}

impl I18n {
    /// Picks the language from the operating system's locale.
    pub fn from_system() -> Self {
        Self::new(&sys_locale::get_locale().unwrap_or_default())
    }

    /// Picks the best shipped language for a locale such as `de-AT` or `de_DE.UTF-8`.
    pub fn new(locale: &str) -> Self {
        let language = select_language(locale);
        Self { language, bundle: bundle(language), fallback: bundle(select_language(FALLBACK)) }
    }

    /// The subtag of the language in use, such as `de`.
    pub fn language(&self) -> &'static str {
        self.language.id
    }

    /// What the language in use calls itself.
    pub fn language_name(&self) -> &'static str {
        self.language.name
    }

    /// The translation of `key`. Falls back to English, then to the key.
    pub fn t(&self, key: &str) -> String {
        self.format(key, None)
    }

    /// The translation of `key` with named arguments.
    pub fn t_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut fluent_args = FluentArgs::new();
        for (name, value) in args {
            // A count is a number, so that plural forms ("1 Datei") match.
            let value = match value.parse::<u64>() {
                Ok(number) if *name == "count" => FluentValue::from(number),
                _ => FluentValue::from(*value),
            };
            fluent_args.set(*name, value);
        }
        self.format(key, Some(&fluent_args))
    }

    fn format(&self, key: &str, args: Option<&FluentArgs>) -> String {
        for bundle in [&self.bundle, &self.fallback] {
            if let Some(pattern) = bundle.get_message(key).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                let text = bundle.format_pattern(pattern, args, &mut errors);
                if errors.is_empty() {
                    return text.into_owned();
                }
                tracing::warn!(key, ?errors, "translation error");
            }
        }
        key.to_owned()
    }
}

/// The shipped language with exactly this subtag.
pub fn find_language(id: &str) -> Option<&'static Language> {
    LANGUAGES.iter().find(|language| language.id == id)
}

/// The language itself matters, not the region.
fn select_language(locale: &str) -> &'static Language {
    let primary = |id: &str| id.split(['-', '_', '.']).next().unwrap_or_default().to_ascii_lowercase();
    let wanted = primary(locale);
    LANGUAGES
        .iter()
        .find(|language| primary(language.id) == wanted)
        .or_else(|| find_language(FALLBACK))
        .expect("the fallback is shipped")
}

fn bundle(language: &'static Language) -> FluentBundle<FluentResource> {
    let resource = FluentResource::try_new(language.source.to_owned()).expect("shipped translations parse");
    let langid: LanguageIdentifier = language.id.parse().expect("valid language id");
    let mut bundle = FluentBundle::new(vec![langid]);
    // Unicode isolation marks would show up as stray characters in GPUI.
    bundle.set_use_isolating(false);
    bundle.set_formatter(Some(match Style::of(language.id).group {
        '.' => number::<'.', _>,
        _ => number::<',', _>,
    }));
    bundle.add_resource(resource).expect("no duplicate keys in shipped translations");
    bundle
}

/// Writes a count with a separator between the thousands.
fn number<const SEPARATOR: char, M>(value: &FluentValue, _: &M) -> Option<String> {
    match value {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "counts are whole")]
        FluentValue::Number(number) => Some(grouped(number.value as u64, SEPARATOR)),
        _ => None,
    }
}

impl gpui_kit::Global for I18n {}

/// Shorthand for views: `t(cx, "key")`.
pub fn t(cx: &gpui_kit::App, key: &str) -> gpui_kit::SharedString {
    cx.global::<I18n>().t(key).into()
}

/// Shorthand for views with arguments.
pub fn t_args(cx: &gpui_kit::App, key: &str, args: &[(&str, &str)]) -> gpui_kit::SharedString {
    cx.global::<I18n>().t_args(key, args).into()
}

/// A field with a translated placeholder that follows when the user changes
/// the language.
pub fn input(key: &'static str, window: &mut Window, cx: &mut Context<InputState>) -> InputState {
    cx.observe_global_in::<I18n>(window, move |input, window, cx| {
        let text = t(cx, key);
        input.set_placeholder(text, window, cx);
    })
    .detach();
    InputState::new(window, cx).placeholder(t(cx, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluent_syntax::ast;
    use std::collections::{BTreeMap, BTreeSet};

    fn keys(source: &str) -> BTreeSet<String> {
        let resource = FluentResource::try_new(source.to_owned()).expect("parses");
        resource
            .entries()
            .filter_map(|entry| match entry {
                ast::Entry::Message(m) => Some(m.id.name.to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn all_languages_have_the_same_keys() {
        let reference = keys(LANGUAGES[0].source);
        assert!(reference.len() > 20);
        for Language { id, source, .. } in LANGUAGES {
            assert_eq!(keys(source), reference, "keys of {id} differ from {}", LANGUAGES[0].id);
        }
    }

    /// Collects the variables of a pattern, also those inside plural forms,
    /// and the names of the plural forms.
    fn look_into(pattern: &ast::Pattern<&str>, variables: &mut BTreeSet<String>, forms: &mut BTreeSet<String>) {
        for element in &pattern.elements {
            let ast::PatternElement::Placeable { expression } = element else { continue };
            let inline = match expression {
                ast::Expression::Inline(inline) => inline,
                ast::Expression::Select { selector, variants } => {
                    for variant in variants {
                        if let ast::VariantKey::Identifier { name } = variant.key {
                            forms.insert(name.to_owned());
                        }
                        look_into(&variant.value, variables, forms);
                    }
                    selector
                }
            };
            if let ast::InlineExpression::VariableReference { id } = inline {
                variables.insert(id.name.to_owned());
            }
        }
    }

    /// The variables and the plural forms of every message.
    fn contents(source: &str) -> BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> {
        let resource = FluentResource::try_new(source.to_owned()).expect("parses");
        let messages = resource.entries().filter_map(|entry| match entry {
            ast::Entry::Message(message) => Some(message),
            _ => None,
        });
        messages
            .map(|message| {
                let (mut variables, mut forms) = Default::default();
                look_into(message.value.as_ref().expect("has a text"), &mut variables, &mut forms);
                (message.id.name.to_owned(), (variables, forms))
            })
            .collect()
    }

    #[test]
    fn no_translation_loses_a_variable_or_a_plural_form() {
        let reference = contents(find_language(FALLBACK).unwrap().source);
        for Language { id, source, .. } in LANGUAGES {
            let needed = ["one", "other"];
            for (key, (variables, forms)) in contents(source) {
                assert_eq!(variables, reference[&key].0, "{id}: variables of {key}");
                // Where English has forms, a language may still do with one text.
                if !forms.is_empty() {
                    assert_eq!(forms, needed.map(str::to_owned).into(), "{id}: forms of {key}");
                }
            }
        }
    }

    /// A value for every argument a translation takes.
    const ARGS: &[(&str, &str)] = &[
        ("count", "2"),
        ("name", "n"),
        ("details", "d"),
        ("file", "settings.damaged.json"),
        ("version", "1.2.3"),
        ("folder", "Bilder"),
        ("size", "5"),
        ("started", "1"),
        ("ended", "2"),
        ("done", "3 GB"),
        ("total", "4 GB"),
        ("source", "s"),
        ("common", "3"),
        ("target", "t"),
        ("number", "1"),
        ("date", "1.1.2026"),
    ];

    #[test]
    fn every_message_formats_without_errors() {
        for Language { id: lang, source, .. } in LANGUAGES {
            let i18n = I18n::new(lang);
            for key in keys(source) {
                let text = i18n.t_args(&key, ARGS);
                assert_ne!(text, key, "{lang}: {key} did not format");
                assert!(!text.contains('\u{2068}'), "no isolation marks");
            }
        }
    }

    #[test]
    fn selects_language_from_locale() {
        assert_eq!(I18n::new("de-AT").language(), "de");
        assert_eq!(I18n::new("de_DE.UTF-8").language(), "de");
        assert_eq!(I18n::new("en-US").language(), "en");
        assert_eq!(I18n::new("ja-JP").language(), "en");
        assert_eq!(I18n::new("").language(), "en");
        // Linux without a language set.
        assert_eq!(I18n::new("C").language(), "en");
        assert_eq!(I18n::new("POSIX").language(), "en");
    }

    #[test]
    fn formats_arguments_and_falls_back_to_key() {
        let de = I18n::new("de");
        assert_eq!(de.t("settings-title"), "Einstellungen");
        assert_eq!(de.t_args("about-version", &[("version", "1.2.3")]), "Version 1.2.3");
        assert_eq!(de.t("does-not-exist"), "does-not-exist");
        assert_eq!(de.t_args("found-open-count", &[("count", "41298")]), "41.298 zu entscheiden");
        assert_eq!(I18n::new("en").t_args("found-open-count", &[("count", "41298")]), "41,298 to decide");
    }
}

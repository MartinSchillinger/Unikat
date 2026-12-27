//! Light and dark appearance, and the colors of Unikat.
//!
//! The colors, font size and corner radii live in `assets/unikat-theme.json`.
//! Views take every color from `cx.theme()`, never from literals. Only the
//! colors of source and target are here, since theme files have no key for
//! them.
//!
//! Unikat follows the operating system by default. The user can pin light
//! or dark instead.

use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui_kit::component::theme::{Theme, ThemeConfig, ThemeMode, ThemeSet};
use gpui_kit::{App, Global, Hsla, Image, ImageFormat, Subscription, Window, WindowAppearance, rgb};
use unikat_core::place::Side;

use crate::settings_file::{self, Section, Setting};

static THEMES: &str = include_str!("../assets/unikat-theme.json");

static MARK_LIGHT: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../assets/mark-light.png").to_vec()))
});
static MARK_DARK: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../assets/mark-dark.png").to_vec())));

/// Unikat's mark: a file and the outline of the copy that went.
pub fn logo_mark(mode: ThemeMode) -> Arc<Image> {
    if mode.is_dark() { MARK_DARK.clone() } else { MARK_LIGHT.clone() }
}

/// The light and dark themes.
fn themes() -> (ThemeConfig, ThemeConfig) {
    let set: ThemeSet = serde_json::from_str(THEMES).expect("assets/unikat-theme.json is valid");
    let (dark, light): (Vec<_>, Vec<_>) = set.themes.into_iter().partition(|theme| theme.mode.is_dark());
    let first = |themes: Vec<ThemeConfig>| themes.into_iter().next().expect("a theme for each mode");
    (first(light), first(dark))
}

/// How source or target look, the same everywhere in Unikat: the source is
/// blue, the target orange.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideColors {
    pub background: Hsla,
    /// Readable on [`Self::background`] and on the window.
    pub text: Hsla,
}

pub fn side_colors(side: Side, mode: ThemeMode) -> SideColors {
    let (background, text) = match (side, mode.is_dark()) {
        (Side::Source, false) => (0xe6effb, 0x1f5fbf),
        (Side::Target, false) => (0xfdefd9, 0x94470a),
        (Side::Source, true) => (0x16294a, 0x9dc1f7),
        (Side::Target, true) => (0x3a2614, 0xf3b27a),
    };
    SideColors { background: rgb(background).into(), text: rgb(text).into() }
}

/// Light, dark, or whatever the operating system uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn as_str(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == value.trim())
    }

    /// The theme mode for this choice, given the system appearance.
    pub fn mode(self, system: WindowAppearance) -> ThemeMode {
        match (self, system) {
            (Appearance::Light, _) => ThemeMode::Light,
            (Appearance::Dark, _) => ThemeMode::Dark,
            (Appearance::System, WindowAppearance::Dark | WindowAppearance::VibrantDark) => ThemeMode::Dark,
            (Appearance::System, WindowAppearance::Light | WindowAppearance::VibrantLight) => ThemeMode::Light,
        }
    }
}

/// The user's appearance choice.
#[derive(Debug, Clone, Default)]
pub struct AppearanceSetting {
    pub appearance: Appearance,
}

impl Global for AppearanceSetting {}

impl Setting for AppearanceSetting {
    const SECTION: &'static str = "appearance";

    fn read(section: &Section) -> Self {
        Self { appearance: section.text("mode").and_then(Appearance::parse).unwrap_or_default() }
    }

    fn write(&self, section: &mut Section) {
        section.set("mode", self.appearance.as_str());
    }
}

/// The current appearance choice.
pub fn appearance(cx: &App) -> Appearance {
    settings_file::get::<AppearanceSetting>(cx).appearance
}

/// Whether the page that is open is always dark.
#[derive(Default)]
struct Darkened(bool);

impl Global for Darkened {}

fn apply(system: WindowAppearance, cx: &mut App) {
    let darkened = cx.default_global::<Darkened>().0;
    let mode = if darkened { ThemeMode::Dark } else { appearance(cx).mode(system) };
    Theme::change(mode, None, cx);
}

/// Makes Unikat dark for looking at pictures, or as the user wants it again.
/// This is no choice of theirs, so it is not remembered.
pub fn darken(darkened: bool, cx: &mut App) {
    if cx.default_global::<Darkened>().0 != darkened {
        cx.set_global(Darkened(darkened));
        apply(cx.window_appearance(), cx);
        cx.refresh_windows();
    }
}

/// Applies Unikat's theme in the chosen appearance and keeps following the
/// system while the choice is "system".
pub fn follow_system(window: &mut Window, cx: &mut App) -> Subscription {
    let (light, dark) = themes();
    Theme::update(cx, |theme| {
        theme.light_theme = Rc::new(light);
        theme.dark_theme = Rc::new(dark);
    });
    apply(window.appearance(), cx);
    window.observe_window_appearance(|window, cx| {
        if appearance(cx) == Appearance::System {
            apply(window.appearance(), cx);
        }
    })
}

/// Switches to another appearance and remembers it.
pub fn set_appearance(appearance: Appearance, window: &mut Window, cx: &mut App) {
    settings_file::update::<AppearanceSetting>(cx, |setting| setting.appearance = appearance);
    apply(window.appearance(), cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_appearance_ignores_the_system() {
        assert!(Appearance::System.mode(WindowAppearance::Dark).is_dark());
        assert!(!Appearance::System.mode(WindowAppearance::VibrantLight).is_dark());
        assert!(!Appearance::Light.mode(WindowAppearance::Dark).is_dark());
        assert!(Appearance::Dark.mode(WindowAppearance::Light).is_dark());
        for appearance in Appearance::ALL {
            assert_eq!(Appearance::parse(appearance.as_str()), Some(appearance));
        }
        assert_eq!(Appearance::parse("lila"), None);
    }

    /// The contrast between two opaque colors, as WCAG 2 defines it.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let color = gpui_kit::Rgba::from(color);
            let linear = |c: f32| if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn source_and_target_are_readable_in_both_modes() {
        let (light, dark) = themes();
        for config in [light, dark] {
            let mut theme = Theme::default();
            theme.mode = config.mode;
            theme.apply_config(&Rc::new(config));
            for side in Side::BOTH {
                let colors = side_colors(side, theme.mode);
                for behind in [colors.background, theme.background] {
                    let contrast = contrast(colors.text, behind);
                    assert!(contrast >= 4.5, "{side:?} in {:?} has a contrast of {contrast}", theme.mode);
                }
            }
        }
    }
}

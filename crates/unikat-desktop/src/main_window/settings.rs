//! The settings: OneDrive accounts, appearance, language, the version and
//! updates.

use super::*;
use crate::i18n::{I18n, t_args};
use crate::language::{LanguageChoice, language_choice, set_language};
use crate::theme::{Appearance, appearance, set_appearance};

impl MainWindow {
    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = appearance(cx);
        let looks = Appearance::ALL.map(|choice| {
            let label = t(
                cx,
                match choice {
                    Appearance::System => "appearance-system",
                    Appearance::Light => "appearance-light",
                    Appearance::Dark => "appearance-dark",
                },
            );
            option(format!("appearance-{}", choice.as_str()), label, choice == current, cx, move |window, cx| {
                set_appearance(choice, window, cx);
            })
        });
        let current = language_choice(cx);
        let languages = LanguageChoice::all().map(|choice| {
            let label = match choice {
                LanguageChoice::System => {
                    t_args(cx, "language-system", &[("name", I18n::from_system().language_name())])
                }
                LanguageChoice::Fixed(language) => language.name.into(),
            };
            option(format!("language-{}", choice.as_str()), label, choice == current, cx, move |_, cx| {
                set_language(choice, cx);
            })
        });
        let languages = languages.collect();
        let about = updates::render_settings(&self.updates, cx);
        div()
            .flex()
            .flex_col()
            .gap_6()
            .px_8()
            .py_5()
            .max_w(px(640.))
            .child(heading(t(cx, "settings-title")))
            .child(accounts::render(cx))
            .child(group("appearance", t(cx, "appearance-title"), looks.into(), cx))
            .child(group("language", t(cx, "language-title"), languages, cx))
            .child(card("about", Role::Group, t(cx, "about-title"), [about.into_any_element()], cx))
            .into_any_element()
    }
}

/// A frame around settings that belong together, under their title.
fn card(
    id: &'static str,
    role: Role,
    title: SharedString,
    content: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .id(id)
        .role(role)
        .test_support()
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .gap_1()
        .p_4()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .child(div().pb_2().font_weight(FontWeight::SEMIBOLD).child(title))
        .children(content)
}

/// Options of which one is chosen, under their title.
fn group(id: &'static str, title: SharedString, options: Vec<AnyElement>, cx: &App) -> impl IntoElement {
    card(id, Role::RadioGroup, title, options, cx)
}

fn option(
    id: String,
    label: SharedString,
    chosen: bool,
    cx: &mut App,
    choose: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let theme = cx.theme().clone();
    div()
        .id(SharedString::from(id))
        .pressable(cx)
        .role(Role::RadioButton)
        .test_support()
        .aria_label(label.clone())
        .aria_selected(chosen)
        .flex()
        .items_center()
        .gap_3()
        .px_2()
        .py_2()
        .rounded(theme.radius)
        .cursor_pointer()
        .hover(|el| el.bg(theme.secondary))
        .child(
            div()
                .flex_none()
                .size_4()
                .rounded_full()
                .border_1()
                .border_color(if chosen { theme.primary } else { theme.muted_foreground })
                .flex()
                .items_center()
                .justify_center()
                .when(chosen, |el| el.child(div().size_2().rounded_full().bg(theme.primary))),
        )
        .child(label)
        .on_click(move |_, window, cx| choose(window, cx))
        .into_any_element()
}

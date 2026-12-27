//! The page with the saved rule sets: a list, and the form for one of them.

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::{AppContext, Entity, Focusable};
use unikat_core::rules::RuleSet;

use super::*;
use crate::controls::{confirm, field, problem};
use crate::i18n::t_args;
use crate::rule_editor::{RuleEditor, Shows};
use crate::rule_library::{self, RuleLibrary};

pub struct RulesPage {
    /// The form, once a rule set is open.
    editor: Entity<RuleEditor>,
    open: bool,
}

impl RulesPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| RuleEditor::new(Shows::All, window, cx));
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<RuleLibrary>(|_, cx| cx.notify()).detach();
        Self { editor, open: false }
    }

    /// Opens a rule set, or a new one. Asks first if that would lose changes.
    fn open(&mut self, rules: Option<RuleSet>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        let open = move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.open = true;
                let new = rules.is_none();
                this.editor.update(cx, |editor, cx| editor.load(rules.clone(), window, cx));
                if new {
                    let name = this.editor.read(cx).name_field().focus_handle(cx);
                    window.focus(&name, cx);
                }
                cx.notify();
            });
        };
        if self.open && self.editor.read(cx).is_changed(cx) {
            confirm_discard(window, cx, open);
        } else {
            window.defer(cx, open);
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.editor.read(cx).seen().map(|rules| rules.name.clone()) else { return };
        let this = cx.entity();
        confirm(
            t_args(cx, "rules-delete-title", &[("name", &name)]),
            t(cx, "rules-delete-text"),
            t(cx, "rules-delete"),
            window,
            cx,
            move |window, cx| {
                this.update(cx, |this, cx| {
                    if this.editor.update(cx, |editor, cx| editor.delete(window, cx)) {
                        this.open = false;
                    }
                    cx.notify();
                });
            },
        );
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let seen = self.editor.read(cx).seen().filter(|_| self.open).map(|rules| rules.name.clone());
        let rule_sets = rule_library::list(cx).to_vec();
        let rows: Vec<_> = rule_sets
            .into_iter()
            .enumerate()
            .map(|(index, rules)| {
                let active = seen.as_ref() == Some(&rules.name);
                let name = SharedString::from(rules.name.clone());
                div()
                    .id(SharedString::from(format!("rule-set-{index}")))
                    .pressable(cx)
                    .role(Role::ListItem)
                    .test_support()
                    .aria_label(name.clone())
                    .aria_selected(active)
                    .px_2()
                    .py_2()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .truncate()
                    .when(active, |el| {
                        el.bg(theme.accent).text_color(theme.accent_foreground).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |el| el.hover(|el| el.bg(theme.list_hover)))
                    .child(name)
                    .on_click(cx.listener(move |this, _, window, cx| this.open(Some(rules.clone()), window, cx)))
            })
            .collect();
        // Not "none yet" if they are only unreadable.
        let none = (rows.is_empty() && rule_library::notices(cx).is_empty())
            .then(|| div().px_2().text_color(theme.muted_foreground).child(t(cx, "rules-none")));
        div()
            .w(px(220.))
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Button::new("rules-new")
                    .outline()
                    .icon(IconName::Plus)
                    .label(t(cx, "rules-new"))
                    .on_click(cx.listener(|this, _, window, cx| this.open(None, window, cx))),
            )
            .children(none)
            .child(
                div()
                    .id("rule-sets")
                    .role(Role::List)
                    .test_support()
                    .aria_label(t(cx, "rules-title"))
                    .flex()
                    .flex_col()
                    .children(rows),
            )
    }

    fn render_form(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let editor = self.editor.read(cx);
        let (saved, changed) = (editor.seen().is_some(), editor.is_changed(cx));
        let error = editor.error().cloned();
        let name = Input::new(editor.name_field()).id("rules-name").aria_label(t(cx, "rules-name"));
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(Button::new("rules-save").primary().label(t(cx, "rules-save")).disabled(saved && !changed).on_click(
                cx.listener(|this, _, window, cx| {
                    this.editor.update(cx, |editor, cx| editor.save(window, cx));
                }),
            ))
            .when(saved, |el| {
                el.child(
                    Button::new("rules-discard")
                        .outline()
                        .label(t(cx, "rules-discard"))
                        .disabled(!changed)
                        .on_click(cx.listener(|this, _, window, cx| this.discard(window, cx))),
                )
                .child(
                    Button::new("rules-save-new")
                        .outline()
                        .label(t(cx, "rules-save-new"))
                        .on_click(cx.listener(|this, _, window, cx| this.save_as_new(window, cx))),
                )
                .child(
                    Button::new("rules-delete")
                        .outline()
                        .label(t(cx, "rules-delete"))
                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                )
            });
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_5()
            .child(div().max_w(px(420.)).child(field(t(cx, "rules-name"), name)))
            .child(self.editor.clone())
            .children(error.map(|error| problem("rules-error", error, cx)))
            .child(buttons)
    }

    /// Goes back to the rule set as it is saved by now.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.editor.read(cx).seen().map(|rules| rules.name.clone()) else { return };
        rule_library::reload(cx);
        let current = rule_library::list(cx).iter().find(|rules| rules.name == name).cloned();
        self.open = current.is_some();
        self.editor.update(cx, |editor, cx| editor.load(current, window, cx));
        cx.notify();
    }

    fn save_as_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let name = editor.draft().name.clone();
            // An unchanged name is taken, so a copy gets one that is free.
            let name = if editor.seen().is_some_and(|seen| seen.name == name) { free_name(&name, cx) } else { name };
            editor.save_as(name, window, cx);
        });
    }
}

/// `Fotos (2)`, or with the next number that no rule set has.
fn free_name(name: &str, cx: &App) -> String {
    let taken =
        |name: &String| rule_library::list(cx).iter().any(|rules| rules.name.to_lowercase() == name.to_lowercase());
    (2..).map(|n| format!("{name} ({n})")).find(|name| !taken(name)).expect("some number is free")
}

/// Asks whether changes to a rule set may be lost.
pub(super) fn confirm_discard(window: &mut Window, cx: &mut App, go_on: impl Fn(&mut Window, &mut App) + 'static) {
    confirm(t(cx, "rules-discard-title"), t(cx, "rules-discard-text"), t(cx, "rules-discard"), window, cx, go_on);
}

/// What is wrong with the saved rule sets.
pub(super) fn render_notices(cx: &App) -> Vec<AnyElement> {
    let notices = rule_library::notices(cx).into_iter().enumerate();
    notices.map(|(index, text)| problem(format!("rules-notice-{index}"), text, cx)).collect()
}

impl Render for RulesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = t(cx, "rules-title");
        let content = if self.open {
            self.render_form(cx).into_any_element()
        } else {
            let muted = cx.theme().muted_foreground;
            div().flex_1().min_w_0().text_color(muted).child(t(cx, "rules-purpose")).into_any_element()
        };
        div()
            .px_8()
            .py_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(title))
            .children(render_notices(cx))
            .child(div().flex().gap_8().child(self.render_list(cx)).child(content))
    }
}

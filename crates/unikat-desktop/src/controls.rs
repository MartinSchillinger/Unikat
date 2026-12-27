//! Controls that several pages use.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, WindowExt};
use gpui_kit::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, Role, SharedString, Styled, TestSupportExt, Window, div,
    prelude::*,
};

use crate::a11y::Pressable;
use crate::i18n::t;

/// One of several options of which one is chosen, with an explanation below
/// if it needs one. The options belong into a [`Role::RadioGroup`].
pub fn option(
    id: impl Into<SharedString>,
    label: SharedString,
    hint: Option<SharedString>,
    chosen: bool,
    cx: &mut App,
    choose: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let theme = cx.theme().clone();
    div()
        .id(id.into())
        .pressable(cx)
        .role(Role::RadioButton)
        .test_support()
        .aria_label(match &hint {
            Some(hint) => format!("{label}. {hint}").into(),
            None => label.clone(),
        })
        .aria_selected(chosen)
        .flex()
        .items_start()
        .gap_3()
        .px_2()
        .py_2()
        .rounded(theme.radius)
        .cursor_pointer()
        .hover(|el| el.bg(theme.secondary))
        .child(
            div()
                .flex_none()
                .mt_0p5()
                .size_4()
                .rounded_full()
                .border_1()
                .border_color(if chosen { theme.primary } else { theme.muted_foreground })
                .flex()
                .items_center()
                .justify_center()
                .when(chosen, |el| el.child(div().size_2().rounded_full().bg(theme.primary))),
        )
        .child(
            div()
                .min_w_0()
                .child(label)
                .children(hint.map(|hint| div().text_xs().text_color(theme.muted_foreground).child(hint))),
        )
        .on_click(move |_, window, cx| choose(window, cx))
        .into_any_element()
}

/// Options of which one is chosen, under the question they answer.
pub fn question(id: &'static str, title: SharedString, options: Vec<AnyElement>) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::RadioGroup)
        .test_support()
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .child(div().pb_1().font_weight(FontWeight::SEMIBOLD).child(title))
        .children(options)
}

/// A control under its name. The control has to bring the name for screen
/// readers itself.
pub fn field(label: SharedString, control: impl IntoElement) -> impl IntoElement {
    div().min_w_0().flex().flex_col().gap_1().child(div().text_xs().child(label)).child(control)
}

type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// An entry of a [`dropdown`].
pub struct Choice {
    label: SharedString,
    current: bool,
    choose: Action,
}

impl Choice {
    /// An entry with its text, whether it is the current one, and what
    /// choosing it does.
    pub fn new(label: SharedString, current: bool, choose: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { label, current, choose: Rc::new(choose) }
    }
}

/// A button that shows the current choice and opens a menu with all of them.
pub fn dropdown(id: &'static str, name: SharedString, choices: Vec<Choice>) -> impl IntoElement {
    let current = choices.iter().find(|choice| choice.current).map(|choice| choice.label.clone()).unwrap_or_default();
    let menu_name = name.clone();
    Button::new(id)
        .outline()
        .w_full()
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().min_w_0().truncate().child(current.clone()))
                .child(Icon::new(IconName::ChevronsUpDown).small().flex_none()),
        )
        .accessibility_label(format!("{name}: {current}"))
        .dropdown_menu(move |menu, _, _| {
            choices.iter().fold(menu.accessibility_label(menu_name.clone()), |menu, choice| {
                let choose = choice.choose.clone();
                let item = PopupMenuItem::new(choice.label.clone()).checked(choice.current);
                menu.item(item.on_click(move |_, window, cx| choose(window, cx)))
            })
        })
}

/// A message about what is wrong, next to where it can be put right.
pub fn problem(id: impl Into<SharedString>, text: SharedString, cx: &App) -> AnyElement {
    div()
        .id(id.into())
        .role(Role::Alert)
        .test_support()
        .aria_label(text.clone())
        .text_color(cx.theme().danger)
        .child(text)
        .into_any_element()
}

/// Asks before something is lost, and goes on only if the user agrees.
pub fn confirm(
    title: SharedString,
    text: SharedString,
    agree: SharedString,
    window: &mut Window,
    cx: &mut App,
    go_on: impl Fn(&mut Window, &mut App) + 'static,
) {
    let go_on = Rc::new(go_on);
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let go_on = go_on.clone();
        dialog
            .confirm()
            .title(title.clone())
            .description(text.clone())
            .ok_text(agree.clone())
            .ok_variant(ButtonVariant::Danger)
            .cancel_text(t(cx, "cancel"))
            .on_ok(move |_, window, cx| {
                go_on(window, cx);
                true
            })
    });
}

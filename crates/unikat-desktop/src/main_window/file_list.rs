//! A long list of files with what happens or happened to each, for the dry
//! run and the logs.

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{KeyDownEvent, UniformListScrollHandle, uniform_list};
use unikat_core::compare::{Kind, Located, Step as Planned};
use unikat_core::place::Side;
use unikat_core::run::{Outcome, State, Way, Why};

use super::*;
use crate::i18n::t_args;
use crate::theme::side_colors;

const ROW: Pixels = px(48.);

/// How much a row stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Plain,
    /// It stays, or something is still open.
    Quiet,
    /// It goes for good, or something did not work.
    Alarming,
}

/// Which copies stay, or where the new one is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stays {
    Copies { side: Side, path: String, more: usize },
    Text(SharedString),
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub what: SharedString,
    pub tone: Tone,
    pub side: Side,
    /// With the folders in front.
    pub path: String,
    pub size: Option<u64>,
    pub stays: Stays,
    pub why: SharedString,
}

/// The folder a file is in, or the top.
fn folder(path: &str, cx: &App) -> SharedString {
    match unikat_core::names::parent(path) {
        "" => t(cx, "found-top"),
        folder => folder.to_owned().into(),
    }
}

/// What a side is called; a single folder has no sides.
pub(super) fn side_name(side: Side, two: bool, cx: &App) -> SharedString {
    match side {
        _ if !two => t(cx, "side-folder"),
        Side::Source => t(cx, "side-source"),
        Side::Target => t(cx, "side-target"),
    }
}

/// The copies that stay, for [`Row::stays`].
pub(super) fn copies(stays: &[Located]) -> Stays {
    match stays {
        [first, more @ ..] => Stays::Copies { side: first.side, path: first.entry.path.clone(), more: more.len() },
        [] => Stays::Text(SharedString::default()),
    }
}

/// How far a file of a run is: a word for it, and why.
pub(super) fn state_text(step: &Planned, state: &State, cx: &App) -> (SharedString, Tone, SharedString) {
    let none = SharedString::default();
    let kind = step.transfer().map(unikat_core::compare::Transfer::kind);
    match state {
        State::Open => (t(cx, "log-open"), Tone::Quiet, none),
        State::Begun(_) | State::Copying | State::Copied(_) | State::Removing { .. } => {
            (t(cx, "log-unclear"), Tone::Alarming, t(cx, "log-unclear-why"))
        }
        State::Done(Outcome::Deleted(Way::Trash)) => (t(cx, "log-trashed"), Tone::Plain, none),
        State::Done(Outcome::Deleted(Way::Forever)) => (t(cx, "log-deleted"), Tone::Plain, none),
        State::Done(Outcome::Presumed(way)) => {
            let what = if *way == Way::Trash { "log-trashed" } else { "log-deleted" };
            (t(cx, what), Tone::Plain, t(cx, "log-presumed-why"))
        }
        State::Done(Outcome::Copied(_)) => (t(cx, "log-copied"), Tone::Plain, none),
        State::Done(Outcome::Moved { way, .. }) => {
            let why = if *way == Way::Trash { "log-original-trashed" } else { "log-original-deleted" };
            (t(cx, "log-moved"), Tone::Plain, t(cx, why))
        }
        State::Done(Outcome::Stayed { why, .. }) => (t(cx, "log-stayed"), Tone::Alarming, why_text(why, cx)),
        State::Done(Outcome::Left(why)) => {
            let what = match kind {
                None => "log-left",
                Some(Kind::Copy) => "log-not-copied",
                Some(Kind::Move) => "log-not-moved",
            };
            (t(cx, what), Tone::Alarming, why_text(why, cx))
        }
    }
}

fn why_text(why: &Why, cx: &App) -> SharedString {
    match why {
        Why::Changed => t(cx, "log-why-changed"),
        Why::Gone => t(cx, "log-why-gone"),
        Why::NoCopy => t(cx, "log-why-no-copy"),
        Why::SameFile => t(cx, "log-why-same-file"),
        Why::NoTrash => t(cx, "log-why-no-trash"),
        Why::NotWhole => t(cx, "log-why-not-whole"),
        Why::Altered(path) => t_args(cx, "log-why-altered", &[("name", path)]),
        Why::Failed(details) => t_args(cx, "log-why-failed", &[("details", details)]),
    }
}

/// Why a file is transferred: it is missing on the other side. A new name is
/// named.
pub(super) fn missing_text(from: Side, path: &str, to: &str, cx: &App) -> SharedString {
    use unikat_core::names::name;
    let missing = t(cx, if from == Side::Source { "plan-why-missing-target" } else { "plan-why-missing-source" });
    if name(path) == name(to) {
        missing
    } else {
        format!("{missing}. {}", t_args(cx, "plan-why-renamed", &[("name", name(to))])).into()
    }
}

/// One of the ways to narrow down the list.
pub(super) struct Filter {
    pub id: &'static str,
    pub label: SharedString,
    pub chosen: bool,
}

/// The ways to narrow down the list, of which one is chosen.
pub(super) fn render_filters(
    filters: Vec<Filter>,
    cx: &App,
    choose: impl Fn(&'static str, &mut App) + Clone + 'static,
) -> AnyElement {
    let theme = cx.theme().clone();
    let filters = filters.into_iter().map(|Filter { id, label, chosen }| {
        let choose = choose.clone();
        div()
            .id(id)
            .pressable(cx)
            .role(Role::RadioButton)
            .test_support()
            .aria_label(label.clone())
            .aria_selected(chosen)
            .px_4()
            .py_1p5()
            .rounded_full()
            .border_1()
            .border_color(if chosen { theme.primary } else { theme.border })
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .when(chosen, |el| el.bg(theme.primary).text_color(theme.primary_foreground))
            .when(!chosen, |el| el.hover(|el| el.bg(theme.secondary)))
            .child(label)
            .on_click(move |_, _, cx| choose(id, cx))
    });
    let filters: Vec<_> = filters.collect();
    div()
        .id("filters")
        .role(Role::RadioGroup)
        .test_support()
        .aria_label(t(cx, "plan-filters"))
        .flex()
        .flex_wrap()
        .gap_2()
        .children(filters)
        .into_any_element()
}

/// The list itself, with `count` rows that `row` makes when they are seen. It
/// takes the height that is left.
pub(super) fn render(
    what: SharedString,
    count: usize,
    two: bool,
    scroll: &UniformListScrollHandle,
    cx: &App,
    row: impl Fn(usize, &App) -> Option<Row> + 'static,
) -> AnyElement {
    let theme = cx.theme().clone();
    let head = |share: f32, text| div().flex_basis(gpui_kit::relative(share)).min_w_0().truncate().child(text);
    let head = div()
        .flex_none()
        .flex()
        .gap_3()
        .px_3()
        .py_2()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .bg(theme.table_head)
        .text_color(theme.table_head_foreground)
        .border_b_1()
        .border_color(theme.border)
        .child(head(0.15, what))
        .child(head(0.23, t(cx, "plan-column-file")))
        .child(head(0.22, t(cx, "plan-column-place")))
        .child(head(0.22, t(cx, "plan-column-stays")))
        .child(head(0.18, t(cx, "plan-column-why")));
    let keys = scroll.clone();
    let rows = uniform_list("files", count, move |range, _, cx| {
        range.filter_map(|i| Some(render_row(i, row(i, cx)?, two, cx))).collect()
    });
    div()
        .flex_1()
        .min_h(px(200.))
        .flex()
        .flex_col()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .child(head)
        .child(
            div()
                .id("file-list")
                .role(Role::List)
                .test_support()
                .aria_label(t(cx, "plan-list"))
                .pressable(cx)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if scroll_by_key(&event.keystroke.key, &keys) {
                        window.refresh();
                        cx.stop_propagation();
                    }
                })
                .relative()
                .flex_1()
                .min_h_0()
                .child(rows.track_scroll(scroll).size_full())
                .vertical_scrollbar(scroll),
        )
        .into_any_element()
}

/// Moves the list. Says `false` for a key that means nothing here.
fn scroll_by_key(key: &str, scroll: &UniformListScrollHandle) -> bool {
    let list = scroll.0.borrow().base_handle.clone();
    let page = list.bounds().size.height;
    let mut offset = list.offset();
    offset.y = match key {
        "down" => offset.y - ROW,
        "up" => offset.y + ROW,
        "pagedown" => offset.y - page,
        "pageup" => offset.y + page,
        "home" => px(0.),
        "end" => -list.max_offset().y,
        _ => return false,
    };
    offset.y = offset.y.clamp(-list.max_offset().y, px(0.));
    list.set_offset(offset);
    true
}

fn render_row(index: usize, row: Row, two: bool, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let name: SharedString = unikat_core::names::name(&row.path).to_owned().into();
    let size = row.size.map(|size| crate::format::size(size, cx));
    let place = |side, path: &str, more: usize| {
        let more = match more {
            0 => SharedString::default(),
            more => t_args(cx, "plan-more-copies", &[("count", &more.to_string())]),
        };
        (side, side_name(side, two, cx), folder(path, cx), more)
    };
    let from = place(row.side, &row.path, 0);
    let stays = match &row.stays {
        Stays::Copies { side, path, more } => Ok(place(*side, path, *more)),
        Stays::Text(text) => Err(text.clone()),
    };
    let spoken = match &stays {
        Ok((_, side, folder, more)) => format!("{side}, {folder} {more}"),
        Err(text) => text.to_string(),
    };
    let label =
        format!("{name}. {}. {}, {}. {}: {spoken}. {}", row.what, from.1, from.2, t(cx, "plan-column-stays"), row.why);

    let cell = |share: f32| div().flex_basis(gpui_kit::relative(share)).min_w_0();
    let muted = |text: SharedString| div().truncate().text_xs().text_color(theme.muted_foreground).child(text);
    let show = |(side, name, folder, more): (Side, SharedString, SharedString, SharedString)| {
        let color = if two { side_colors(side, theme.mode).text } else { theme.foreground };
        let head = if more.is_empty() { name } else { format!("{name} {more}").into() };
        div()
            .child(div().truncate().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(color).child(head))
            .child(div().truncate().child(folder))
    };
    let tag = div().truncate().font_weight(FontWeight::SEMIBOLD).child(row.what.clone());
    let tag = match row.tone {
        Tone::Plain => tag,
        Tone::Quiet => tag.text_color(theme.muted_foreground),
        Tone::Alarming => tag.text_color(theme.danger),
    };
    let tooltip: SharedString = [Some(row.path.as_str()), Some(row.why.as_ref()).filter(|why| !why.is_empty())]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
        .into();
    div()
        .id(index)
        .role(Role::ListItem)
        .test_support()
        .aria_label(label)
        .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx))
        .h(ROW)
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .border_b_1()
        .border_color(theme.border)
        .child(cell(0.15).child(tag))
        .child(
            cell(0.23).child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(name)).children(size.map(muted)),
        )
        .child(cell(0.22).child(show(from)))
        .child(cell(0.22).child(match stays {
            Ok(copies) => show(copies),
            Err(text) => div().child(div().truncate().child(text)),
        }))
        .child(cell(0.18).child(div().line_clamp(2).text_xs().child(row.why)))
        .into_any_element()
}

/// The rows as a table to save, with the names of the columns on top.
pub(super) fn table(what: SharedString, rows: Vec<Row>, two: bool, cx: &App) -> Vec<Vec<String>> {
    let head = ["plan-column-place", "plan-column-file", "plan-column-bytes", "plan-column-stays", "plan-column-why"];
    let head = std::iter::once(what).chain(head.map(|key| t(cx, key))).map(|name| name.to_string()).collect();
    let rows = rows.into_iter().map(|row| {
        let stays = match row.stays {
            Stays::Copies { side, path, more } => {
                let more = if more > 0 {
                    t_args(cx, "plan-more-copies", &[("count", &more.to_string())])
                } else {
                    SharedString::default()
                };
                format!("{}: {path} {more}", side_name(side, two, cx)).trim_end().to_owned()
            }
            Stays::Text(text) => text.to_string(),
        };
        vec![
            row.what.to_string(),
            side_name(row.side, two, cx).to_string(),
            row.path,
            row.size.map(|size| size.to_string()).unwrap_or_default(),
            stays,
            row.why.to_string(),
        ]
    });
    std::iter::once(head).chain(rows).collect()
}

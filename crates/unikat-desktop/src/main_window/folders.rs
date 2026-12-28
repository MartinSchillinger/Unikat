//! Which folders of two places belong together, what one of them lacks, and
//! what of that is to be copied or moved.
//!
//! Whatever the user marks here only changes the plan: nothing is transferred
//! before the dry run.

use std::collections::HashSet;

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{EventEmitter, UniformListScrollHandle, relative, uniform_list};
use unikat_core::compare::{Comparison, FileId, FolderPair, FolderSide, Kind};

use super::dry_run::{count_text, footer};
use super::duplicates::{folder_name, notice, render_nothing};
use super::file_list::{Filter, render_filters, side_name};
use super::*;
use crate::controls::problem;
use crate::search_run::Finished;
use crate::theme::side_colors;

const PAIR_HEIGHT: Pixels = px(40.);
const LINE_HEIGHT: Pixels = px(34.);

/// The user wants to see what would be done.
pub struct ShowPlan;

/// Which folders are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Different,
    Alone,
}

impl Show {
    const ALL: [(Self, &'static str); 3] =
        [(Show::All, "folders-all"), (Show::Different, "folders-different"), (Show::Alone, "folders-alone")];

    fn includes(self, pair: &FolderPair) -> bool {
        let is_alone = pair.source.is_none() || pair.target.is_none();
        match self {
            Show::All => true,
            Show::Different => !is_alone && !pair.is_same(),
            Show::Alone => is_alone,
        }
    }
}

/// A line in one of the two boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// How many files are missing on the other side, with a way to choose all.
    Missing(usize),
    /// The translation key of what the next files are, and their number.
    Heading(&'static str, usize),
    /// A missing file.
    Choice(FileId),
    /// One that is somewhere else on the other side.
    Elsewhere(FileId),
    Unclear(FileId),
}

/// The paths of two folders, which name a pair.
type Paths = (Option<String>, Option<String>);

fn paths(pair: &FolderPair) -> Paths {
    let path = |side: &Option<FolderSide>| side.as_ref().map(|side| side.path.clone());
    (path(&pair.source), path(&pair.target))
}

fn at(pair: &FolderPair, side: Side) -> Option<&FolderSide> {
    match side {
        Side::Source => pair.source.as_ref(),
        Side::Target => pair.target.as_ref(),
    }
}

/// One of two texts, depending on which side is the other one.
fn by_other(side: Side, target: &'static str, source: &'static str) -> &'static str {
    if side == Side::Source { target } else { source }
}

pub struct FoldersPage {
    run: Entity<SearchRun>,
    show: Show,
    /// The [`SearchRun::pairings`] that `pairs` belong to.
    pairings: usize,
    pairs: Vec<FolderPair>,
    /// The pairs that are shown, as positions in `pairs`.
    listed: Vec<usize>,
    open: Option<usize>,
    /// The pair that opens once there is a new list.
    wanted: Option<Paths>,
    /// What the boxes show of the open pair, the source first.
    lines: [Vec<Line>; 2],
    /// Missing files the user does not want to transfer.
    left_out: HashSet<FileId>,
    scroll: UniformListScrollHandle,
    line_scrolls: [UniformListScrollHandle; 2],
}

impl EventEmitter<ShowPlan> for FoldersPage {}

impl FoldersPage {
    pub fn new(run: Entity<SearchRun>, cx: &mut Context<Self>) -> Self {
        cx.observe(&run, |_, _, cx| cx.notify()).detach();
        Self {
            run,
            show: Show::All,
            pairings: 0,
            pairs: Vec::new(),
            listed: Vec::new(),
            open: None,
            wanted: None,
            lines: Default::default(),
            left_out: HashSet::new(),
            scroll: UniformListScrollHandle::new(),
            line_scrolls: [UniformListScrollHandle::new(), UniformListScrollHandle::new()],
        }
    }

    /// Compares the folders again if something about them changed. That can
    /// take a moment, so it waits until the page is seen.
    fn refresh(&mut self, cx: &App) {
        let run = self.run.read(cx);
        let Some(finished) = run.finished().filter(|_| run.pairings() != self.pairings) else { return };
        self.pairings = run.pairings();
        let wanted = self.wanted.take();
        let open = self.open.map(|i| paths(&self.pairs[i]));
        self.pairs = finished.comparison.folder_pairs();
        let find = |wanted: Option<Paths>| {
            let wanted = wanted?;
            self.pairs.iter().position(|pair| paths(pair) == wanted)
        };
        let is_chosen = wanted.is_some();
        let open = find(wanted)
            .or_else(|| find(open))
            // What is the same needs no look.
            .or_else(|| self.pairs.iter().position(|pair| !pair.is_same()));
        if is_chosen && open.is_some_and(|open| !self.show.includes(&self.pairs[open])) {
            self.show = Show::All;
        }
        self.open(open);
        self.list();
        if is_chosen && let Some(at) = self.listed.iter().position(|&i| Some(i) == self.open) {
            self.scroll.scroll_to_item(at, gpui_kit::ScrollStrategy::Center);
        }
    }

    fn show(&mut self, show: Show, cx: &mut Context<Self>) {
        self.show = show;
        self.list();
        self.scroll.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
        cx.notify();
    }

    /// Lists the pairs that are to be shown. If the open one is not among them,
    /// the first one opens.
    fn list(&mut self) {
        self.listed = (0..self.pairs.len()).filter(|&i| self.show.includes(&self.pairs[i])).collect();
        if !self.open.is_some_and(|open| self.listed.contains(&open)) {
            self.open(self.listed.first().copied());
        }
    }

    fn open(&mut self, pair: Option<usize>) {
        self.open = pair;
        self.lines = Side::BOTH.map(|side| {
            let Some(folder) = pair.and_then(|pair| at(&self.pairs[pair], side)) else { return Vec::new() };
            let mut lines = Vec::new();
            if !folder.missing.is_empty() {
                lines.push(Line::Missing(folder.missing.len()));
                lines.extend(folder.missing.iter().copied().map(Line::Choice));
            }
            if !folder.elsewhere.is_empty() {
                let key = by_other(side, "folders-elsewhere-target", "folders-elsewhere-source");
                lines.push(Line::Heading(key, folder.elsewhere.len()));
                lines.extend(folder.elsewhere.iter().copied().map(Line::Elsewhere));
            }
            if !folder.unclear.is_empty() {
                let key = by_other(side, "folders-unclear-target", "folders-unclear-source");
                lines.push(Line::Heading(key, folder.unclear.len()));
                lines.extend(folder.unclear.iter().copied().map(Line::Unclear));
            }
            lines
        });
        for scroll in &self.line_scrolls {
            scroll.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
        }
    }

    /// The folder of the open pair on this side, and the path of the other.
    fn folder(&self, side: Side) -> Option<(&FolderSide, Option<&str>)> {
        let pair = &self.pairs[self.open?];
        Some((at(pair, side)?, at(pair, side.other()).map(|other| &other.path[..])))
    }

    /// The missing files on this side that can be transferred.
    fn choices(&self, side: Side, comparison: &Comparison) -> Vec<FileId> {
        let missing = self.folder(side).map(|(folder, _)| &folder.missing[..]).unwrap_or_default();
        missing.iter().copied().filter(|&id| !comparison.goes(id)).collect()
    }

    /// Chooses files or takes that back. What is marked in this folder already
    /// says what is to happen with those that are added.
    fn choose(&mut self, side: Side, file: Option<FileId>, chosen: bool, cx: &mut Context<Self>) {
        let Some(finished) = self.run.read(cx).finished() else { return };
        let comparison = &finished.comparison;
        let choices = self.choices(side, comparison);
        let kind = choices.iter().find_map(|&id| comparison.transfer_of(id)).filter(|_| chosen);
        let files = file.map_or(choices, |file| vec![file]);
        for file in &files {
            if chosen {
                self.left_out.remove(file)
            } else {
                self.left_out.insert(*file)
            };
        }
        self.transfer(side, &files, kind, cx);
    }

    /// Marks the chosen files to be copied or moved. If they all are already,
    /// takes that back.
    fn mark(&mut self, side: Side, kind: Kind, cx: &mut Context<Self>) {
        let Some(finished) = self.run.read(cx).finished() else { return };
        let comparison = &finished.comparison;
        let mut files = self.choices(side, comparison);
        files.retain(|file| !self.left_out.contains(file));
        let is_marked = files.iter().all(|&file| comparison.transfer_of(file) == Some(kind));
        self.transfer(side, &files, (!is_marked).then_some(kind), cx);
    }

    fn transfer(&self, side: Side, files: &[FileId], kind: Option<Kind>, cx: &mut Context<Self>) {
        let other = self.folder(side).and_then(|(_, other)| other.map(ToOwned::to_owned));
        self.run.update(cx, |run, cx| run.transfer(files, other.as_deref(), kind, cx));
        cx.notify();
    }

    fn find(&self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let Some((folder, _)) = self.folder(side) else { return };
        let (this, path) = (cx.entity(), folder.path.clone());
        folder_search::open(&self.run, (side, &folder.path), folder.files, window, cx, move |hit, cx| {
            this.update(cx, |this, cx| {
                let (path, hit) = (path.clone(), hit.to_owned());
                this.wanted = Some(match side {
                    Side::Source => (Some(path.clone()), Some(hit.clone())),
                    Side::Target => (Some(hit.clone()), Some(path.clone())),
                });
                // Even if nothing changes by that, it is shown.
                this.run.update(cx, |run, cx| run.assign(side, &path, &hit, cx));
                cx.notify();
            });
        });
    }

    fn render_notices(&self, finished: &Finished, cx: &App) -> Vec<AnyElement> {
        let run = self.run.read(cx);
        let comparison = &finished.comparison;
        let mut notices = Vec::new();
        if run.is_locked() {
            notices.push(notice("folders-locked", t(cx, "found-locked"), cx));
        } else if !comparison.can_transfer() {
            notices.push(notice("folders-same-place", t(cx, "folders-same-place"), cx));
        }
        for (i, (side, error)) in comparison.incomplete().iter().enumerate() {
            let name = run.place(*side).map(|place| format::place(place, cx)).unwrap_or_default();
            let args = [("name", &*name), ("details", &*crate::accounts::describe(error, cx))];
            notices.push(problem(format!("folders-incomplete-{i}"), t_args(cx, "folders-incomplete", &args), cx));
        }
        notices
    }

    fn render_list(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let head = |share: f32, text: SharedString, side: Option<Side>| {
            let color = side.map_or(theme.table_head_foreground, |side| side_colors(side, theme.mode).text);
            div().flex_basis(relative(share)).min_w_0().truncate().text_color(color).child(text)
        };
        let place = |side| {
            let place = self.run.read(cx).place(side).map(|place| format::short_place(place, cx)).unwrap_or_default();
            SharedString::from(format!("{}: {place}", side_name(side, true, cx)))
        };
        let head = div()
            .flex_none()
            .flex()
            .gap_3()
            .px_3()
            .py_2()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .bg(theme.table_head)
            .border_b_1()
            .border_color(theme.border)
            .child(head(0.3, place(Side::Source), Some(Side::Source)))
            .child(head(0.1, t(cx, "folders-files"), None))
            .child(head(0.3, place(Side::Target), Some(Side::Target)))
            .child(head(0.1, t(cx, "folders-files"), None))
            .child(head(0.2, t(cx, "folders-result"), None));
        let rows = uniform_list(
            "folder-pairs-rows",
            self.listed.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|i| Some(this.render_pair(*this.listed.get(i)?, cx))).collect::<Vec<_>>()
            }),
        );
        div()
            .flex_1()
            .min_h(px(120.))
            .flex()
            .flex_col()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .child(head)
            .child(
                div()
                    .id("folder-pairs")
                    .role(Role::RadioGroup)
                    .test_support()
                    .aria_label(t(cx, "folders-list"))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(rows.track_scroll(&self.scroll).size_full())
                    .when(self.listed.is_empty(), |el| {
                        let none = t(cx, "folders-none-shown");
                        el.child(div().absolute().top_2().px_3().text_color(theme.muted_foreground).child(none))
                    })
                    .vertical_scrollbar(&self.scroll),
            )
    }

    fn render_pair(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let pair = &self.pairs[index];
        let chosen = self.open == Some(index);
        let result = result(pair, cx);
        let spoken = Side::BOTH.into_iter().filter_map(|side| {
            let folder = at(pair, side)?;
            let files = count_text("folders-count", folder.files, cx);
            Some(format!("{}: {}, {files}", side_name(side, true, cx), folder_name(&folder.path, cx)))
        });
        let label = format!("{}. {result}", spoken.collect::<Vec<_>>().join(". "));
        let cell = |share: f32| div().flex_basis(relative(share)).min_w_0();
        let cells = Side::BOTH.into_iter().flat_map(|side| {
            let folder = at(pair, side);
            let name = folder.map(|folder| folder_name(&folder.path, cx));
            let files = folder.map(|folder| format::number(folder.files, cx));
            // The end of a path tells more than its start.
            let name = div()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis_start()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name.unwrap_or_else(|| "–".into()));
            [cell(0.3).child(name), cell(0.1).child(files.unwrap_or_else(|| "–".into()))]
        });
        div()
            .id(("folder-pair", index))
            .pressable(cx)
            .role(Role::RadioButton)
            .test_support()
            .aria_label(label)
            .aria_selected(chosen)
            .h(PAIR_HEIGHT)
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .when(chosen, |el| el.bg(theme.accent).text_color(theme.accent_foreground))
            .when(!chosen, |el| el.hover(|el| el.bg(theme.secondary)))
            .children(cells)
            .child(cell(0.2).truncate().when(pair.is_same(), |el| el.text_color(theme.muted_foreground)).child(result))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open(Some(index));
                cx.notify();
            }))
            .into_any_element()
    }

    /// One folder of the open pair, and what the other one lacks of it.
    fn render_box(&self, side: Side, finished: &Finished, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let colors = side_colors(side, theme.mode);
        let can_change = finished.comparison.can_transfer() && !self.run.read(cx).is_locked();
        let id = |name: &str| SharedString::from(format!("folders-{name}-{}", side_id(side)));
        let frame = div()
            .id(id("box"))
            .role(Role::Group)
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden();
        let head = div().flex_none().flex().items_center().gap_3().px_3().py_2().bg(colors.background);
        let tag = div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(colors.text);
        let tag = tag.child(side_name(side, true, cx));
        let Some((folder, other)) = self.folder(side) else {
            let text = match self.folder(side.other()) {
                Some((other, _)) if can_change && !other.missing.is_empty() => {
                    t_args(cx, "folders-new-folder", &[("folder", &folder_name(&other.path, cx))])
                }
                _ => t(cx, "folders-no-counterpart"),
            };
            let text = div().p_3().text_color(theme.muted_foreground).child(text);
            return frame.aria_label(side_name(side, true, cx)).child(head.child(tag)).child(text).into_any_element();
        };

        let name = folder_name(&folder.path, cx);
        let mut details = count_text("folders-count", folder.files, cx).to_string();
        if other.is_some() {
            details = format!("{details}, {}", count_text("folders-common", folder.common, cx));
        }
        let find = Button::new(id("find"))
            .outline()
            .icon(IconName::FolderSearch)
            .label(t(cx, by_other(side, "folders-find-target", "folders-find-source")))
            .disabled(self.run.read(cx).is_locked())
            .on_click(cx.listener(move |this, _, window, cx| this.find(side, window, cx)));
        let head = head
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(tag)
                    .child(
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis_start()
                            .font_weight(FontWeight::BOLD)
                            .child(name.clone()),
                    )
                    .child(div().text_xs().truncate().child(details.clone())),
            )
            .child(div().flex_none().child(find));

        let index = usize::from(side == Side::Target);
        let lines = &self.lines[index];
        let content = if lines.is_empty() {
            let text = t(cx, "folders-nothing-missing");
            div().flex_1().p_3().text_color(theme.muted_foreground).child(text).into_any_element()
        } else {
            let rows = uniform_list(
                id("rows"),
                lines.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range.filter_map(|i| this.render_line(side, i, cx)).collect::<Vec<_>>()
                }),
            );
            div()
                .id(id("files"))
                .role(Role::List)
                .test_support()
                .aria_label(name.clone())
                .relative()
                .flex_1()
                .min_h_0()
                .child(rows.track_scroll(&self.line_scrolls[index]).size_full())
                .vertical_scrollbar(&self.line_scrolls[index])
                .into_any_element()
        };
        let unchecked = (folder.unchecked > 0).then(|| {
            let text = count_text("folders-unchecked", folder.unchecked, cx);
            div().flex_none().px_3().py_1().text_xs().text_color(theme.muted_foreground).child(text)
        });
        let buttons = (can_change && !folder.missing.is_empty())
            .then(|| self.render_buttons(side, &finished.comparison, cx).into_any_element());
        frame
            .aria_label(format!("{}: {name}. {details}", side_name(side, true, cx)))
            .child(head)
            .child(content)
            .children(unchecked)
            .children(buttons)
            .into_any_element()
    }

    fn render_buttons(&self, side: Side, comparison: &Comparison, cx: &Context<Self>) -> impl IntoElement + use<> {
        let choices = self.choices(side, comparison);
        let none = choices.iter().all(|file| self.left_out.contains(file));
        let button = |kind, name: &str, label, marked_label| {
            let marked = choices.iter().filter(|&&file| comparison.transfer_of(file) == Some(kind)).count();
            let label = if marked > 0 { count_text(marked_label, marked, cx) } else { t(cx, label) };
            Button::new(SharedString::from(format!("folders-{name}-{}", side_id(side))))
                .when(marked > 0, |button| button.primary().icon(IconName::Check))
                .when(marked == 0, Button::outline)
                .toggled(marked > 0)
                .label(label)
                .disabled(none)
                .on_click(cx.listener(move |this, _, _, cx| this.mark(side, kind, cx)))
        };
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap_2()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(button(Kind::Copy, "copy", "folders-copy", "folders-copies-marked"))
            .child(button(Kind::Move, "move", "folders-move", "folders-moves-marked"))
    }

    fn render_line(&self, side: Side, i: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        let comparison = &run.finished()?.comparison;
        let line = *self.lines[usize::from(side == Side::Target)].get(i)?;
        let can_change = comparison.can_transfer() && !run.is_locked();
        let id = |name: &str| SharedString::from(format!("folders-{name}-{}-{i}", side_id(side)));
        let row = div()
            .id(id("line"))
            .role(Role::ListItem)
            .test_support()
            .h(LINE_HEIGHT)
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .px_3();
        let name = |file| SharedString::from(comparison.file(file).1.name().to_owned());
        let row = match line {
            Line::Missing(count) => {
                let choices = self.choices(side, comparison);
                let all = !choices.is_empty() && !choices.iter().any(|file| self.left_out.contains(file));
                let text = count_text(by_other(side, "folders-missing-target", "folders-missing-source"), count, cx);
                let select = can_change.then(|| {
                    Checkbox::new(SharedString::from(format!("folders-all-{}", side_id(side))))
                        .label(t(cx, "folders-select-all"))
                        .checked(all)
                        .disabled(choices.is_empty())
                        .on_click(cx.listener(move |this, on: &bool, _, cx| this.choose(side, None, *on, cx)))
                });
                row.aria_label(text.clone())
                    .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(text))
                    .children(select)
            }
            Line::Heading(key, count) => {
                let text = count_text(key, count, cx);
                row.aria_label(text.clone())
                    .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(text))
            }
            Line::Choice(file) => {
                let goes = comparison.goes(file);
                let what = match comparison.transfer_of(file) {
                    _ if goes => Some("folders-will-go"),
                    Some(Kind::Copy) => Some("folders-will-copy"),
                    Some(Kind::Move) => Some("folders-will-move"),
                    None => None,
                };
                let what = what.map(|what| t(cx, what)).unwrap_or_default();
                let size = format::size(comparison.file(file).1.size, cx);
                let select = Checkbox::new(id("file"))
                    .label(name(file))
                    .checked(!goes && !self.left_out.contains(&file))
                    .disabled(goes)
                    .on_click(cx.listener(move |this, on: &bool, _, cx| this.choose(side, Some(file), *on, cx)));
                let shown = div().flex_1().min_w_0().overflow_hidden();
                row.aria_label(format!("{}, {size}. {what}", name(file)))
                    .child(if can_change { shown.child(select) } else { shown.truncate().child(name(file)) })
                    .child(div().flex_none().text_xs().text_color(theme.primary).child(what))
                    .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(size))
            }
            Line::Elsewhere(file) => {
                let copies = comparison.same_content(side.other(), file);
                let place = copies.first().map(|&copy| comparison.file(copy).1.path.clone()).unwrap_or_default();
                let more = match copies.len() {
                    0 | 1 => SharedString::default(),
                    copies => count_text("plan-more-copies", copies - 1, cx),
                };
                let other = side_colors(side.other(), theme.mode).text;
                let place = format!("{place} {more}").trim_end().to_owned();
                // The heading above says in words on which side that is.
                row.aria_label(format!("{}. {}: {place}", name(file), side_name(side.other(), true, cx)))
                    .child(div().flex_1().min_w_0().truncate().child(name(file)))
                    .child(
                        div()
                            .flex_basis(relative(0.6))
                            .min_w_0()
                            .text_right()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis_start()
                            .text_xs()
                            .text_color(other)
                            .child(place),
                    )
            }
            Line::Unclear(file) => {
                row.aria_label(name(file)).child(div().flex_1().min_w_0().truncate().child(name(file)))
            }
        };
        Some(row.into_any_element())
    }

    fn render_finished(&self, finished: &Finished, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if self.run.read(cx).place(Side::Target).is_none() {
            let (title, purpose) = (t(cx, "step-folders"), t(cx, "step-folders-purpose"));
            return empty(IconName::FolderTree, title, purpose, t(cx, "folders-one-place"), cx).into_any_element();
        }
        let notices = self.render_notices(finished, cx);
        let frame = div().flex_1().min_h_0().px_8().py_4().flex().flex_col().gap_3().children(notices);
        if self.pairs.is_empty() {
            return frame.child(render_nothing(t(cx, "folders-none"), cx)).into_any_element();
        }
        let filters = Show::ALL.map(|(show, id)| {
            let count = self.pairs.iter().filter(|pair| show.includes(pair)).count();
            Filter { id, label: count_text(id, count, cx), chosen: show == self.show }
        });
        let list = self.render_list(cx);
        let boxes = Side::BOTH.map(|side| self.render_box(side, finished, cx));
        let hint = if self.run.read(cx).is_locked() { SharedString::default() } else { t(cx, "folders-hint") };
        let footer = footer(cx)
            .items_center()
            .child(div().flex_1().min_w_0().text_color(theme.muted_foreground).child(hint))
            .child(
                Button::new("folders-dry-run")
                    .primary()
                    .label(t(cx, "found-dry-run"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ShowPlan))),
            );
        let this = cx.entity();
        let filters = render_filters(filters.into(), cx, move |id, cx| {
            this.update(cx, |this, cx| {
                if let Some((show, _)) = Show::ALL.iter().find(|(_, known)| *known == id) {
                    this.show(*show, cx);
                }
            });
        });
        frame
            .child(filters)
            .child(list)
            .children(
                self.open
                    .is_some()
                    .then(|| div().flex_basis(relative(0.5)).min_h(px(200.)).flex().gap_4().children(boxes)),
            )
            .child(footer)
            .into_any_element()
    }
}

/// For the ids of what is there on both sides.
fn side_id(side: Side) -> &'static str {
    by_other(side, "source", "target")
}

/// How two folders differ, in a few words.
fn result(pair: &FolderPair, cx: &App) -> SharedString {
    let (Some(source), Some(target)) = (&pair.source, &pair.target) else { return t(cx, "folders-no-counterpart") };
    let is_covered = |side: &FolderSide| side.common + side.unchecked >= side.files;
    match source.files.cmp(&target.files) {
        _ if pair.is_same() => t(cx, "folders-same"),
        std::cmp::Ordering::Greater => count_text("folders-source-more", source.files - target.files, cx),
        std::cmp::Ordering::Less => count_text("folders-target-more", target.files - source.files, cx),
        std::cmp::Ordering::Equal if is_covered(source) && is_covered(target) => t(cx, "folders-not-sure"),
        std::cmp::Ordering::Equal => t(cx, "folders-other-files"),
    }
}

impl Render for FoldersPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        let cx = &*cx;
        let run = self.run.read(cx);
        let (title, purpose) = (t(cx, "step-folders"), t(cx, "step-folders-purpose"));
        if let Some(reason) = run.failure() {
            return div().p_8().child(problem("folders-failed", reason.clone(), cx)).into_any_element();
        }
        match run.finished() {
            Some(finished) => self.render_finished(finished, cx),
            None => empty(IconName::FolderTree, title, purpose, t(cx, "folders-searching"), cx).into_any_element(),
        }
    }
}

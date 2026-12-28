//! The files with identical content, and which of them stay.
//!
//! While the search runs, the page shows how far it is. Then it lists the
//! duplicates by folder, and what could not be checked. Whatever the user
//! decides here only changes the list: nothing is deleted before the dry run.

use std::collections::BTreeMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::{EventEmitter, ListAlignment, ListState, UniformListScrollHandle, list, relative, size, uniform_list};
use unikat_core::compare::{By, Comparison, Duplicate, FileId, State, Total};
use unikat_core::names;
use unikat_core::picture::PictureSize;
use unikat_core::place::Scope;
use unikat_core::rules::{DeleteIn, Keep, RuleSet};

use super::*;
use crate::controls::problem;
use crate::i18n;
use crate::previews::{self, Preview, Previews};
use crate::search_run::Finished;
use crate::theme::side_colors;

/// How high an entry in the list of folders is. They all are the same, so that
/// a long list stays fast.
const FOLDER_HEIGHT: Pixels = px(48.);

/// About how high a duplicate is, until it was shown once.
const ROW_HEIGHT: Pixels = px(72.);

/// What the user wants to do next.
pub enum Wish {
    /// Ends the search and goes back to setting it up.
    Cancel,
    /// Searches the same places again.
    Again,
    /// Shows what would be done.
    Continue,
    /// Judges the open folder one by one: these duplicates, by their
    /// positions.
    Judge(Vec<usize>),
}

/// What of the result is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Open,
    Unchecked,
}

/// The duplicates whose first copy lies in one folder.
struct Folder {
    side: Side,
    path: String,
    /// Positions in [`Comparison::duplicates`].
    duplicates: Vec<usize>,
    /// What the additional copies take.
    redundant: u64,
}

impl Folder {
    fn all(comparison: &Comparison) -> Vec<Self> {
        let mut folders: BTreeMap<(Side, &str), Self> = BTreeMap::new();
        for (i, duplicate) in comparison.duplicates().iter().enumerate() {
            let (side, entry) = comparison.file(duplicate.copies()[0]);
            let path = names::parent(&entry.path);
            let folder = folders.entry((side, path)).or_insert_with(|| Self {
                side,
                path: path.to_owned(),
                duplicates: Vec::new(),
                redundant: 0,
            });
            folder.duplicates.push(i);
            if *duplicate.state() != State::SameFile {
                let copies = duplicate.copies().len() as u64 - 1;
                folder.redundant = folder.redundant.saturating_add(duplicate.size().saturating_mul(copies));
            }
        }
        folders.into_values().collect()
    }

    fn open(&self, comparison: &Comparison) -> usize {
        self.duplicates.iter().filter(|&&i| is_open(&comparison.duplicates()[i])).count()
    }
}

fn is_open(duplicate: &Duplicate) -> bool {
    *duplicate.state() == State::Open
}

/// Whether the rules leave every decision to the user.
fn always_asks(scope: &Scope, rules: &RuleSet) -> bool {
    match scope {
        Scope::Two { .. } => rules.delete_in == DeleteIn::Ask,
        Scope::One(_) => rules.keep == Keep::Ask,
    }
}

pub struct DuplicatesPage {
    run: Entity<SearchRun>,
    previews: Entity<Previews>,
    show: Show,
    filter: Entity<InputState>,
    /// The [`SearchRun::results`] that `folders` belong to.
    results: usize,
    folders: Vec<Folder>,
    /// The folders in the list on the left, as positions in `folders`.
    listed: Vec<usize>,
    /// The one that is open.
    folder: Option<usize>,
    /// Its duplicates that are shown. What the user decides stays here until
    /// they look at something else, so that they can change their mind.
    rows: Vec<usize>,
    folder_scroll: UniformListScrollHandle,
    row_list: ListState,
    unchecked_list: ListState,
}

impl EventEmitter<Wish> for DuplicatesPage {}

impl DuplicatesPage {
    pub fn new(
        run: Entity<SearchRun>,
        previews: Entity<Previews>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| i18n::input("found-folder-filter", window, cx));
        cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list_folders(cx);
            }
        })
        .detach();
        cx.observe(&run, |this, _, cx| this.run_changed(cx)).detach();
        cx.observe(&previews, |_, _, cx| cx.notify()).detach();
        let rows = || ListState::new(0, ListAlignment::Top, px(300.));
        Self {
            run,
            previews,
            show: Show::All,
            filter,
            results: 0,
            folders: Vec::new(),
            listed: Vec::new(),
            folder: None,
            rows: Vec::new(),
            folder_scroll: UniformListScrollHandle::new(),
            row_list: rows(),
            unchecked_list: rows(),
        }
    }

    fn run_changed(&mut self, cx: &mut Context<Self>) {
        let run = self.run.read(cx);
        if let Some(finished) = run.finished()
            && run.results() != self.results
        {
            self.results = run.results();
            // The folder that is open stays open in the new list.
            let open = self.folder.map(|i| (self.folders[i].side, self.folders[i].path.clone()));
            self.folders = Folder::all(&finished.comparison);
            self.folder = open.and_then(|(side, path)| {
                self.folders.iter().position(|folder| folder.side == side && folder.path == path)
            });
            self.unchecked_list.reset_with_uniform_height(finished.comparison.unchecked().len(), ROW_HEIGHT);
            self.list_folders(cx);
            self.open_folder(self.folder, cx);
        } else {
            // A decision can add or take away a button.
            self.row_list.remeasure();
        }
        cx.notify();
    }

    fn show(&mut self, show: Show, cx: &mut Context<Self>) {
        self.show = show;
        self.list_folders(cx);
        self.open_folder(self.folder, cx);
    }

    /// Lists the folders that fit to what is typed and shown. If the open one
    /// is not among them, the first one opens.
    fn list_folders(&mut self, cx: &mut Context<Self>) {
        let Some(finished) = self.run.read(cx).finished() else { return };
        let named = self.named_as_typed(cx);
        let fits =
            |folder: &Folder| (self.show != Show::Open || folder.open(&finished.comparison) > 0) && named(folder);
        self.listed = (0..self.folders.len()).filter(|&i| fits(&self.folders[i])).collect();
        if !self.folder.is_some_and(|open| self.listed.contains(&open)) {
            self.open_folder(self.listed.first().copied(), cx);
        }
        cx.notify();
    }

    /// Whether the name of a folder fits to the filter.
    fn named_as_typed(&self, cx: &App) -> impl Fn(&Folder) -> bool + use<> {
        let typed = names::key(self.filter.read(cx).value().trim());
        move |folder| typed.is_empty() || names::key(&folder.path).contains(&typed)
    }

    fn open_folder(&mut self, folder: Option<usize>, cx: &mut Context<Self>) {
        self.folder = folder;
        let Some(finished) = self.run.read(cx).finished() else { return };
        let duplicates = finished.comparison.duplicates();
        let shown = |i: &usize| self.show != Show::Open || is_open(&duplicates[*i]);
        self.rows = match folder {
            Some(folder) => self.folders[folder].duplicates.iter().copied().filter(shown).collect(),
            None => Vec::new(),
        };
        self.row_list.reset_with_uniform_height(self.rows.len(), ROW_HEIGHT);
        cx.notify();
    }

    /// What is judged one by one in this folder: what the user did not decide
    /// yet, or everything if they decided all of it.
    fn to_judge(&self, comparison: &Comparison) -> Vec<usize> {
        let duplicates = comparison.duplicates();
        let by_user = |i: &usize| matches!(duplicates[*i].state(), State::Keep { by: By::User, .. });
        let decidable = self.rows.iter().copied().filter(|&i| duplicates.get(i).is_some_and(Duplicate::is_decidable));
        let (decided, left): (Vec<_>, Vec<_>) = decidable.partition(by_user);
        if left.is_empty() { decided } else { left }
    }

    /// The next folder after the open one with something to decide, of those
    /// that fit to the filter.
    fn next_open_folder(&self, cx: &App) -> Option<usize> {
        let comparison = &self.run.read(cx).finished()?.comparison;
        let after = self.folder.map_or(0, |folder| folder + 1);
        let others = (after..self.folders.len()).chain(0..after.saturating_sub(1));
        let named = self.named_as_typed(cx);
        others.into_iter().find(|&i| named(&self.folders[i]) && self.folders[i].open(comparison) > 0)
    }

    /// The name of the folder that [`Self::judge_next`] opens.
    pub fn next_to_judge(&self, cx: &App) -> Option<SharedString> {
        self.next_open_folder(cx).map(|i| folder_name(&self.folders[i].path, cx))
    }

    /// Opens the next folder with something to decide, and judges it one by
    /// one.
    pub fn judge_next(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.next_open_folder(cx) else { return };
        self.show = Show::Open;
        self.open_folder(Some(folder), cx);
        self.list_folders(cx);
        self.judge(cx);
    }

    fn judge(&mut self, cx: &mut Context<Self>) {
        if let Some(finished) = self.run.read(cx).finished() {
            cx.emit(Wish::Judge(self.to_judge(&finished.comparison)));
        }
    }

    /// The name of the folder that is open.
    pub fn open_folder_name(&self, cx: &App) -> SharedString {
        self.folder.map(|i| folder_name(&self.folders[i].path, cx)).unwrap_or_default()
    }

    fn render_searching(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        let progress = run.progress();
        let (title, bar) = match progress.compared {
            None => (t(cx, "search-listing"), None),
            Some((done, of)) => (t(cx, "search-comparing"), Some((done, of))),
        };
        let listed = Side::BOTH.into_iter().zip(progress.listed).filter_map(|(side, files)| {
            let name = format::place(run.place(side)?, cx);
            let text = t_args(cx, "search-listed", &[("name", &name), ("count", &files.to_string())]);
            Some(div().text_color(side_colors(side, theme.mode).text).child(text))
        });
        div()
            .id("searching")
            .role(Role::Group)
            .test_support()
            .aria_label(title.clone())
            .px_8()
            .py_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(title.clone()))
            .children(progress.synced.then(|| notice("found-synced", t(cx, "found-synced"), cx)))
            .child(div().flex().flex_col().gap_1().children(listed))
            .child(render_bar(title, bar, cx))
            .child(div().text_color(theme.muted_foreground).child(t(cx, "search-changes-nothing")))
            .child(
                Button::new("search-cancel")
                    .outline()
                    .self_start()
                    .label(t(cx, "search-cancel"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Wish::Cancel))),
            )
            .into_any_element()
    }

    fn render_again(&self, cx: &Context<Self>) -> Button {
        Button::new("search-again")
            .outline()
            .icon(IconName::RefreshCw)
            .label(t(cx, "search-again"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Wish::Again)))
    }

    /// What the user has to know about the result as a whole.
    fn render_notices(&self, finished: &Finished, cx: &Context<Self>) -> Vec<AnyElement> {
        let run = self.run.read(cx);
        let comparison = &finished.comparison;
        let mut notices = Vec::new();
        if run.is_locked() {
            notices.push(notice("found-locked", t(cx, "found-locked"), cx));
        }
        for (i, (side, error)) in comparison.incomplete().iter().enumerate() {
            let name = run.place(*side).map(|place| format::place(place, cx)).unwrap_or_default();
            let args = [("name", &*name), ("details", &*crate::accounts::describe(error, cx))];
            notices.push(problem(format!("found-incomplete-{i}"), t_args(cx, "found-incomplete", &args), cx));
        }
        if comparison.is_synced() {
            notices.push(notice("found-synced", t(cx, "found-synced"), cx));
        }
        if !comparison.unknown_exclusions().is_empty() {
            let folders = comparison.unknown_exclusions().join(", ");
            let text = t_args(cx, "found-unknown-exclusions", &[("details", &folders)]);
            notices.push(notice("found-unknown-exclusions", text, cx));
        }
        if run.is_locked() || comparison.is_synced() {
            return notices;
        }
        let progress = run.progress();
        let to_download = comparison.to_download();
        if run.is_confirming() {
            let title = t(cx, "search-comparing");
            let row =
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(div().flex_1().min_w_0().child(render_bar(title, progress.compared, cx)))
                    .child(Button::new("found-download-stop").outline().label(t(cx, "found-download-stop")).on_click(
                        cx.listener(|this, _, _, cx| this.run.update(cx, |run, cx| run.stop_confirming(cx))),
                    ));
            notices.push(row.into_any_element());
        } else if to_download != Total::default() {
            let (count, size) = (to_download.files.to_string(), format::size(to_download.bytes, cx));
            let text = t_args(cx, "found-download", &[("count", &count), ("size", &size)]);
            let row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_4()
                .child(div().flex_1().min_w(px(280.)).child(notice("found-download", text, cx)))
                .child(
                    Button::new("found-download-start")
                        .primary()
                        .label(t(cx, "found-download-start"))
                        .on_click(cx.listener(|this, _, _, cx| this.run.update(cx, |run, cx| run.confirm(cx)))),
                );
            notices.push(row.into_any_element());
        }
        notices
    }

    fn render_shows(&self, comparison: &Comparison, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let open = comparison.duplicates().iter().filter(|duplicate| is_open(duplicate)).count();
        let shows = [
            (Show::All, "found-all", comparison.duplicates().len()),
            (Show::Open, "found-open", open),
            (Show::Unchecked, "found-unchecked", comparison.unchecked().len()),
        ];
        let shows = shows.map(|(show, key, count)| {
            let chosen = self.show == show;
            let label = SharedString::from(format!("{} {}", t(cx, key), format::number(count, cx)));
            div()
                .id(key)
                .pressable(cx)
                .role(Role::RadioButton)
                .test_support()
                .aria_label(label.clone())
                .aria_selected(chosen)
                .px_3()
                .py_1p5()
                .rounded_full()
                .border_1()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .when(chosen, |el| {
                    el.bg(theme.primary).border_color(theme.primary).text_color(theme.primary_foreground)
                })
                .when(!chosen, |el| el.border_color(theme.border).hover(|el| el.bg(theme.secondary)))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.show(show, cx)))
        });
        div()
            .id("found-show")
            .role(Role::RadioGroup)
            .test_support()
            .aria_label(t(cx, "found-show"))
            .flex()
            .flex_wrap()
            .gap_2()
            .children(shows)
    }

    fn render_folders(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let entries = uniform_list(
            "found-folder-list",
            self.listed.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|i| this.render_folder(*this.listed.get(i)?, cx)).collect::<Vec<_>>()
            }),
        );
        let name = t(cx, "found-folder-filter");
        div()
            .w(relative(0.28))
            .min_w(px(160.))
            .max_w(px(240.))
            .flex_none()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.filter).id("found-folder-filter").aria_label(name))
            .child(
                div()
                    .id("found-folders")
                    .role(Role::RadioGroup)
                    .test_support()
                    .aria_label(t(cx, "found-folders"))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(entries.track_scroll(&self.folder_scroll).size_full())
                    .when(self.listed.is_empty(), |el| {
                        let muted = cx.theme().muted_foreground;
                        el.child(div().absolute().top_0().px_2().text_color(muted).child(t(cx, "found-no-folders")))
                    })
                    .vertical_scrollbar(&self.folder_scroll),
            )
    }

    fn render_folder(&self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        let folder = self.folders.get(index)?;
        let comparison = &run.finished()?.comparison;
        let chosen = self.folder == Some(index);
        let name = folder_name(&folder.path, cx);
        let open = folder.open(comparison).to_string();
        let details = if self.show == Show::Open {
            t_args(cx, "found-open-count", &[("count", &open)])
        } else if folder.redundant == 0 {
            t(cx, "found-same-only")
        } else {
            let (count, size) = (folder.duplicates.len().to_string(), format::size(folder.redundant, cx));
            t_args(cx, "found-duplicates-count", &[("count", &count), ("size", &size)])
        };
        // Where two places are compared, both can have such a folder.
        let side = run.place(Side::Target).map(|_| side_name(folder.side, cx));
        let label = match &side {
            Some(side) => format!("{side}: {name}. {details}"),
            None => format!("{name}. {details}"),
        };
        let entry = div()
            .id(("found-folder", index))
            .pressable(cx)
            .role(Role::RadioButton)
            .test_support()
            .aria_label(label)
            .aria_selected(chosen)
            .h(FOLDER_HEIGHT)
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded(theme.radius)
            .cursor_pointer()
            .when(chosen, |el| el.bg(theme.accent).text_color(theme.accent_foreground))
            .when(!chosen, |el| el.hover(|el| el.bg(theme.secondary)))
            .child(Icon::new(IconName::Folder).flex_none().text_color(side_colors(folder.side, theme.mode).text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    // The end of a path tells more than its start.
                    .child(
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis_start()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(div().text_xs().text_color(theme.muted_foreground).truncate().child(details)),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.open_folder(Some(index), cx)));
        Some(entry.into_any_element())
    }

    /// The duplicates of the open folder.
    fn render_open_folder(&self, folder: &Folder, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        let title = folder_name(&folder.path, cx);
        let head = |text: SharedString| div().text_xs().font_weight(FontWeight::SEMIBOLD).child(text);
        let columns: Vec<_> = match run.place(Side::Target) {
            Some(_) => Side::BOTH
                .into_iter()
                .filter_map(|side| {
                    let place = format::short_place(run.place(side)?, cx);
                    let text = format!("{}: {place}", side_name(side, cx)).into();
                    Some(head(text).truncate().text_color(side_colors(side, theme.mode).text))
                })
                .collect(),
            None => vec![head(t(cx, "found-copies"))],
        };
        let rows = list(
            self.row_list.clone(),
            cx.processor(|this, row, _, cx| {
                let preview = this.preview(row, cx);
                this.render_row(row, preview.as_ref(), cx)
            }),
        );
        let can_judge =
            !run.is_locked() && run.finished().is_some_and(|finished| !self.to_judge(&finished.comparison).is_empty());
        let judge = can_judge.then(|| {
            Button::new("found-judge")
                .outline()
                .flex_none()
                .icon(IconName::Eye)
                .label(t(cx, "found-judge"))
                .on_click(cx.listener(|this, _, _, cx| this.judge(cx)))
        });
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_4()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .id("found-folder-title")
                                    .role(Role::Heading)
                                    .test_support()
                                    .aria_level(2)
                                    .aria_label(title.clone())
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child(title),
                            )
                            .child(div().text_color(theme.muted_foreground).child(self.rule(cx))),
                    )
                    .children(judge),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .pl_3()
                            .pr_5()
                            .py_2()
                            .bg(theme.secondary)
                            .border_b_1()
                            .border_color(theme.border)
                            .child(head(t(cx, "found-file")).flex_1().min_w_0())
                            .children(columns.into_iter().map(|column| column.flex_1().min_w_0())),
                    )
                    .child(
                        div()
                            .id("found-rows")
                            .role(Role::List)
                            .test_support()
                            .aria_label(t(cx, "step-duplicates"))
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(rows.size_full())
                            .vertical_scrollbar(&self.row_list),
                    ),
            )
    }

    /// What the rules say, in a sentence.
    fn rule(&self, cx: &App) -> SharedString {
        let Search { scope, rules } = self.run.read(cx).setup();
        let key = match (scope, rules.delete_in, &rules.keep) {
            (Scope::Two { .. }, DeleteIn::Source, _) => "found-rule-source",
            (Scope::Two { .. }, DeleteIn::Target, _) => "found-rule-target",
            (Scope::One(_), _, Keep::Oldest) => "found-rule-oldest",
            (Scope::One(_), _, Keep::Newest) => "found-rule-newest",
            (Scope::One(_), _, Keep::InFolder(folder)) => {
                return t_args(cx, "found-rule-folder", &[("folder", folder)]);
            }
            (Scope::Two { .. }, DeleteIn::Ask, _) | (Scope::One(_), _, Keep::Ask) => "found-rule-ask",
        };
        t(cx, key)
    }

    /// A small picture of a row. All copies look the same.
    fn preview(&self, row: usize, cx: &mut Context<Self>) -> Option<Preview> {
        let comparison = &self.run.read(cx).finished()?.comparison;
        let copy = comparison.duplicates().get(*self.rows.get(row)?)?.copies()[0];
        self.previews.update(cx, |previews, cx| previews.show(copy, PictureSize::Small, cx))
    }

    /// One content, with all its copies.
    fn render_row(&self, row: usize, preview: Option<&Preview>, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        // The list can ask once more for a row of the last result.
        let (Some(finished), Some(&index)) = (run.finished(), self.rows.get(row)) else {
            return div().into_any_element();
        };
        let comparison = &finished.comparison;
        let Some(duplicate) = comparison.duplicates().get(index) else { return div().into_any_element() };
        let name = SharedString::from(comparison.file(duplicate.copies()[0]).1.name().to_owned());
        let Search { scope, rules } = run.setup();
        let (by_user, note) = match duplicate.state() {
            State::Open if always_asks(scope, rules) => (false, None),
            State::Open => (false, Some("found-no-rule")),
            State::Keep { by: By::User, .. } => (true, Some("found-decided")),
            State::Keep { .. } => (false, None),
            State::SameFile => (false, Some("found-same-file")),
            State::Unconfirmed => (false, Some("found-unconfirmed")),
        };
        let decidable = !run.is_locked() && duplicate.is_decidable();
        let keeps_all =
            matches!(duplicate.state(), State::Keep { copies, .. } if copies.len() == duplicate.copies().len());
        let (bytes, note) = (format::size(duplicate.size(), cx), note.map(|key| t(cx, key)));

        let sides: &[Side] = if run.place(Side::Target).is_some() { &Side::BOTH } else { &[Side::Source] };
        let columns = sides.iter().map(|&side| {
            let copies = duplicate.copies().iter().enumerate();
            let copies = copies.filter(|&(_, &copy)| comparison.file(copy).0 == side);
            let copies: Vec<_> = copies
                .map(|(i, &copy)| self.render_copy(finished, index, duplicate, (i, copy), decidable, cx))
                .collect();
            let nothing = copies.is_empty().then(|| {
                div().px_2().py_1().text_xs().text_color(theme.muted_foreground).child(t(cx, "found-not-here"))
            });
            div().flex_1().min_w_0().flex().flex_col().gap_1().children(copies).children(nothing)
        });
        let columns: Vec<_> = columns.collect();

        let all = duplicate.copies().to_vec();
        let small = |id: String, key: &str, cx: &App| {
            let label = t(cx, key);
            let full = format!("{name}: {label}");
            Button::new(SharedString::from(id)).link().xsmall().px_0().label(label).accessibility_label(full)
        };
        let buttons = decidable.then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .when(!keeps_all, |el| {
                    el.child(small(format!("keep-all-{index}"), "found-keep-all", cx).on_click(
                        cx.listener(move |this, _, _, cx| this.run.update(cx, |run, cx| run.keep(index, &all, cx))),
                    ))
                })
                .when(by_user, |el| {
                    el.child(small(format!("reset-{index}"), "found-reset", cx).on_click(
                        cx.listener(move |this, _, _, cx| this.run.update(cx, |run, cx| run.reset(index, cx))),
                    ))
                })
        });
        let label = match &note {
            Some(note) => format!("{name}, {bytes}. {note}"),
            None => format!("{name}, {bytes}"),
        };
        div()
            .id(("found-row", index))
            .role(Role::ListItem)
            .test_support()
            .aria_label(label)
            .w_full()
            .flex()
            .gap_3()
            .pl_3()
            // Leaves room for the scrollbar.
            .pr_5()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap_3()
                    .child(previews::thumbnail(preview, &name, size(px(60.), px(44.)), cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(name.clone()))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(bytes))
                            .children(note.map(|note| div().text_xs().child(note)))
                            .children(buttons),
                    ),
            )
            .children(columns)
            .into_any_element()
    }

    /// One copy, and what happens to it. A click keeps it and none of the
    /// others.
    fn render_copy(
        &self,
        finished: &Finished,
        index: usize,
        duplicate: &Duplicate,
        (position, copy): (usize, FileId),
        decidable: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let (side, entry) = finished.comparison.file(copy);
        let storage = finished.search.storage(side);
        let goes = duplicate.goes(copy);
        let (icon, word) = match duplicate.state() {
            State::Open => (None, "found-ask"),
            State::Keep { .. } if goes && storage.is_some_and(|storage| storage.has_trash()) => {
                (Some(IconName::Trash), "found-trash")
            }
            State::Keep { .. } if goes => (Some(IconName::Trash), "found-deletes"),
            State::Keep { .. } | State::SameFile | State::Unconfirmed => (Some(IconName::Check), "found-keeps"),
        };
        let stays = matches!(duplicate.state(), State::Keep { .. }) && !goes;
        let word = t(cx, word);
        // The name is on the left already, unless this copy has another one.
        let folder = names::parent(&entry.path);
        let is_named = entry.name() != finished.comparison.file(duplicate.copies()[0]).1.name();
        let place = if is_named { entry.path.clone().into() } else { folder_name(folder, cx) };
        let details = SharedString::from(format!("{place}, {}", format::date(entry.modified, cx)));
        let shared = storage.is_some_and(|storage| storage.shared(entry)).then(|| t(cx, "found-shared"));
        let mut label = format!("{details}: {word}");
        if self.run.read(cx).place(Side::Target).is_some() {
            label = format!("{}, {label}", side_name(side, cx));
        }
        if let Some(shared) = &shared {
            label = format!("{label}. {shared}");
        }

        let colors = side_colors(side, theme.mode);
        let body = div()
            .id(SharedString::from(format!("copy-{index}-{position}")))
            .test_support()
            .aria_label(label)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(theme.radius)
            .border_1()
            .when(stays, |el| el.bg(colors.background).text_color(colors.text).border_color(colors.text))
            .when(!stays, |el| el.border_color(theme.border))
            .when(goes, |el| el.text_color(theme.muted_foreground))
            .children(icon.map(|icon| Icon::new(icon).small().flex_none()))
            .child(
                div()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(word))
                    .child(div().text_xs().child(details))
                    .children(shared.map(|shared| div().text_xs().text_color(theme.warning).child(shared))),
            );
        let body = if decidable {
            body.pressable(cx).role(Role::Button).cursor_pointer().hover(|el| el.border_color(theme.primary)).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.run.update(cx, |run, cx| run.keep(index, &[copy], cx));
                }),
            )
        } else {
            body.role(Role::Note)
        };
        // With two copies, keeping this one as well is keeping all.
        let also = match duplicate.state() {
            State::Keep { copies, .. } if decidable && goes && duplicate.copies().len() > 2 => {
                let mut copies = copies.clone();
                copies.push(copy);
                let text = t(cx, "found-keep-also");
                Some(
                    Button::new(SharedString::from(format!("also-{index}-{position}")))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Plus)
                        .accessibility_label(format!("{text}: {place}"))
                        .tooltip(text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run.update(cx, |run, cx| run.keep(index, &copies, cx));
                        })),
                )
            }
            _ => None,
        };
        div().flex().items_center().gap_1().child(body).children(also).into_any_element()
    }

    fn render_unchecked(&self, comparison: &Comparison, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if comparison.unchecked().is_empty() {
            return render_nothing(t(cx, "found-unchecked-none"), cx);
        }
        let head = |key| div().flex_1().min_w_0().child(t(cx, key));
        let rows =
            list(self.unchecked_list.clone(), cx.processor(|this, row, _, cx| this.render_unchecked_row(row, cx)));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_color(theme.muted_foreground).child(t(cx, "found-unchecked-text")))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .pl_3()
                            .pr_5()
                            .py_2()
                            .bg(theme.secondary)
                            .border_b_1()
                            .border_color(theme.border)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .children(["found-file", "found-folder", "found-reason"].map(head)),
                    )
                    .child(
                        div()
                            .id("unchecked-rows")
                            .role(Role::List)
                            .test_support()
                            .aria_label(t(cx, "found-unchecked"))
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(rows.size_full())
                            .vertical_scrollbar(&self.unchecked_list),
                    ),
            )
            .into_any_element()
    }

    fn render_unchecked_row(&self, row: usize, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        let found = run.finished().and_then(|finished| finished.comparison.unchecked().get(row));
        let Some((side, unchecked)) = found else { return div().into_any_element() };
        let name = SharedString::from(names::name(&unchecked.path).to_owned());
        let folder = folder_name(names::parent(&unchecked.path), cx);
        let folder = match run.place(Side::Target) {
            Some(_) => format!("{}: {folder}", side_name(*side, cx)).into(),
            None => folder,
        };
        let reason = format::reason(&unchecked.reason, cx);
        div()
            .id(("unchecked", row))
            .role(Role::ListItem)
            .test_support()
            .aria_label(format!("{name}, {folder}. {reason}"))
            .w_full()
            .flex()
            .gap_3()
            .pl_3()
            // Leaves room for the scrollbar.
            .pr_5()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(name))
            .child(div().flex_1().min_w_0().text_color(side_colors(*side, theme.mode).text).child(folder))
            .child(div().flex_1().min_w_0().child(reason))
            .into_any_element()
    }

    fn render_finished(&self, finished: &Finished, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let comparison = &finished.comparison;
        let locked = self.run.read(cx).is_locked();
        let content = match self.folder {
            _ if self.show == Show::Unchecked => self.render_unchecked(comparison, cx),
            _ if self.folders.is_empty() => render_nothing(t(cx, "found-none"), cx),
            None if self.show == Show::Open && self.filter.read(cx).value().is_empty() => {
                render_nothing(t(cx, "found-none-open"), cx)
            }
            folder => div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap_5()
                .child(self.render_folders(cx))
                .children(folder.map(|folder| self.render_open_folder(&self.folders[folder], cx)))
                .into_any_element(),
        };
        let hint = (!locked && !comparison.duplicates().is_empty()).then(|| t(cx, "found-hint"));
        div()
            .flex_1()
            .min_h_0()
            .px_8()
            .py_4()
            .flex()
            .flex_col()
            .gap_4()
            .children(self.render_notices(finished, cx))
            .child(self.render_shows(comparison, cx))
            .child(content)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(div().flex_1().min_w_0().text_color(theme.muted_foreground).children(hint))
                    .child(self.render_again(cx))
                    .child(
                        Button::new("found-dry-run")
                            .primary()
                            .icon(IconName::ListChecks)
                            .label(t(cx, "found-dry-run"))
                            .disabled(comparison.duplicates().is_empty())
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Wish::Continue))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for DuplicatesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let run = self.run.read(cx);
        let content = match (run.failure(), run.finished()) {
            (Some(reason), _) => div()
                .px_8()
                .py_5()
                .flex()
                .flex_col()
                .items_start()
                .gap_4()
                .child(problem("search-failed", reason.clone(), cx))
                .child(self.render_again(cx))
                .into_any_element(),
            (None, Some(finished)) => self.render_finished(finished, cx),
            (None, None) => self.render_searching(cx),
        };
        div().flex_1().min_h_0().flex().flex_col().child(content)
    }
}

/// What a folder is called in the lists. The top has no name of its own.
pub(super) fn folder_name(path: &str, cx: &App) -> SharedString {
    if path.is_empty() { t(cx, "found-top") } else { path.to_owned().into() }
}

pub(super) fn side_name(side: Side, cx: &App) -> SharedString {
    t(
        cx,
        match side {
            Side::Source => "side-source",
            Side::Target => "side-target",
        },
    )
}

/// How much could be free, for next to the title.
pub(super) fn render_redundant(bytes: u64, cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (size, text) = (format::size(bytes, cx), t(cx, "found-redundant"));
    div()
        .id("found-redundant")
        .role(Role::Status)
        .test_support()
        .aria_label(format!("{size} {text}"))
        .flex_none()
        .flex()
        .items_baseline()
        .gap_2()
        .child(div().text_2xl().font_weight(FontWeight::BOLD).text_color(theme.primary).child(size))
        .child(div().text_color(theme.muted_foreground).child(text))
}

/// How much of what has to be read was read. Nothing is known before the
/// first file.
fn render_bar(name: SharedString, read: Option<(Total, Total)>, cx: &App) -> AnyElement {
    let bar = Progress::new("progress").accessibility_label(name);
    let Some((done, of)) = read.filter(|(_, of)| of.bytes > 0) else { return bar.loading(true).into_any_element() };
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "it is only a bar")]
    let percent = (done.bytes as f64 / of.bytes as f64 * 100.) as f32;
    let args = [("done", &*format::size(done.bytes, cx)), ("total", &*format::size(of.bytes, cx))];
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(bar.value(percent))
        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(t_args(cx, "search-compared", &args)))
        .into_any_element()
}

/// Something the user should know that is no error.
pub(super) fn notice(id: &'static str, text: SharedString, cx: &App) -> AnyElement {
    let theme = cx.theme();
    div()
        .id(id)
        .role(Role::Note)
        .test_support()
        .aria_label(text.clone())
        .px_3()
        .py_2()
        .rounded(theme.radius)
        .bg(theme.accent)
        .text_color(theme.accent_foreground)
        .child(text)
        .into_any_element()
}

/// Stands where a list would be if there was anything in it.
pub(super) fn render_nothing(text: SharedString, cx: &App) -> AnyElement {
    div()
        .id("found-nothing")
        .role(Role::Note)
        .test_support()
        .aria_label(text.clone())
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .text_color(cx.theme().muted_foreground)
        .child(text)
        .into_any_element()
}

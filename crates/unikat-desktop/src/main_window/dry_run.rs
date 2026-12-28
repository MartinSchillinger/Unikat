//! What would be done, doing it, and what came of it.

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::progress::Progress;
use gpui_kit::{Entity, EventEmitter, UniformListScrollHandle};
use unikat_core::compare::{By, Kind, Plan, Step as Planned, Total, Untouched};
use unikat_core::onedrive::AccountKind;
use unikat_core::place::{Place, Scope, Side};
use unikat_core::run::log::Logged;
use unikat_core::run::place_of;

use super::file_list::{self, Filter, Row, Stays, Tone, copies, missing_text};
use super::logs::render_done;
use super::*;
use crate::controls::problem;
use crate::deletion::{Deletion, Ended, Order};
use crate::i18n::t_args;
use crate::search_run::SearchRun;
use crate::{accounts, export, format};

/// The user wants to start over.
pub struct SearchAgain;

/// What of the list is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Show {
    #[default]
    All,
    Deleted,
    Transferred,
    Untouched,
}

pub struct DryRunPage {
    search: Option<Entity<SearchRun>>,
    deletion: Entity<Deletion>,
    /// Made when it is needed, and again after every decision.
    plan: Option<Arc<Plan>>,
    /// [`Plan::steps`] of it.
    steps: Arc<[Planned]>,
    show: Show,
    scroll: UniformListScrollHandle,
    /// What came of the run that ended.
    done: Option<Arc<Logged>>,
    /// Whether only the files are shown with which something did not work.
    only_left: bool,
    /// The user was asked about files that the trash did not take.
    asked: bool,
    /// The run that works is about the plan of this page, not from a log.
    started: bool,
    /// The plan was carried out, so it says nothing about the files any more.
    spent: bool,
    _search: Option<Subscription>,
}

impl EventEmitter<SearchAgain> for DryRunPage {}

impl DryRunPage {
    pub fn new(deletion: Entity<Deletion>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&deletion, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&deletion, window, |this, _, _: &Ended, window, cx| this.ended(window, cx)).detach();
        Self {
            search: None,
            deletion,
            plan: None,
            steps: Arc::default(),
            show: Show::default(),
            scroll: UniformListScrollHandle::new(),
            done: None,
            only_left: false,
            asked: false,
            started: false,
            spent: false,
            _search: None,
        }
    }

    /// Shows what would be done with the result of this search.
    pub fn set_search(&mut self, search: Entity<SearchRun>, cx: &mut Context<Self>) {
        self._search = Some(cx.observe(&search, |this, _, cx| {
            this.plan = None;
            cx.notify();
        }));
        (self.search, self.plan, self.show) = (Some(search), None, Show::default());
        (self.started, self.spent) = (false, false);
        cx.notify();
    }

    /// Forgets the search, which was called off.
    pub fn clear_search(&mut self, cx: &mut Context<Self>) {
        (self.search, self.plan, self._search) = (None, None, None);
        cx.notify();
    }

    /// What is to be done, once the search is finished. `None` after that was
    /// done.
    fn order(&mut self, cx: &App) -> Option<Order> {
        let search = self.search.as_ref().filter(|_| !self.spent)?.read(cx);
        let finished = search.finished()?;
        let plan = match &self.plan {
            Some(plan) => plan.clone(),
            None => {
                let plan = Arc::new(finished.comparison.plan());
                self.steps = plan.steps().into();
                self.plan.insert(plan).clone()
            }
        };
        let setup = search.setup();
        Some(Order { search: finished.search.clone(), scope: setup.scope.clone(), rules: setup.rules.clone(), plan })
    }

    /// Asks whether to do it, and says what cannot be taken back.
    pub fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.deletion.update(cx, |deletion, cx| deletion.can_start(cx)) {
            return;
        }
        let Some(order) = self.order(cx).filter(|order| !order.plan.is_empty()) else { return };
        let steps = self.steps.clone();
        let on = |side| concerned(&steps, |step| step.removes() && step.file().side == side);
        let sides = Side::BOTH.map(|side| (side, on(side)));
        let (mut trash, mut forever) = (Vec::new(), Vec::new());
        for (side, files) in sides.into_iter().filter(|(_, files)| !files.is_empty()) {
            let has_trash = has_trash(&order, side);
            if has_trash { &mut trash } else { &mut forever }.push((side, files));
        }
        let mut text = Vec::new();
        for (kind, key) in [(Kind::Copy, "run-copy-text"), (Kind::Move, "run-move-text")] {
            for side in Side::BOTH {
                let total = order.plan.transferred(side, kind);
                if total.files > 0 {
                    text.push(place_text(key, &order.scope, side.other(), total, cx));
                }
            }
        }
        let transfers = order.plan.transfers().len();
        if transfers > 0 {
            text.push(t(cx, "run-transfer-checks"));
        }
        for (side, files) in &forever {
            text.push(place_text("run-forever-text", &order.scope, *side, total(&steps, files), cx));
        }
        if !forever.is_empty() {
            text.push(t(cx, "run-forever-copies"));
        }
        for (side, files) in &trash {
            text.push(place_text("run-trash-text", &order.scope, *side, total(&steps, files), cx));
            text.extend(retention(&order.scope, *side, cx));
        }
        let shared = concerned(&steps, |step| step.removes() && is_shared(&order, step));
        if !shared.is_empty() {
            text.push(count_text("run-shared-text", shared.len(), cx));
        }
        if !(trash.is_empty() && forever.is_empty()) {
            text.push(t(cx, "run-checks"));
        }
        let agreed: HashSet<usize> = forever.iter().flat_map(|(_, files)| files).copied().collect();
        let (title, agree) = match (agreed.len(), transfers) {
            (0, 0) => (count_text("run-trash-title", steps.len(), cx), t(cx, "run-trash-agree")),
            (0, _) => (t(cx, "run-title"), t(cx, "run-agree")),
            (forever, 0) => (t(cx, "run-forever-title"), count_text("run-forever-agree", forever, cx)),
            (forever, _) => (t(cx, "run-forever-title"), count_text("run-forever-agree-all", forever, cx)),
        };
        let this = cx.entity();
        confirm(title, text, agree, !agreed.is_empty(), window, cx, move |cx| {
            this.update(cx, |this, cx| {
                (this.asked, this.started) = (false, true);
                if let Some(search) = &this.search {
                    search.update(cx, |search, cx| search.lock(cx));
                }
                this.deletion.update(cx, |deletion, cx| deletion.start(order.clone(), agreed.clone(), cx));
            });
        });
    }

    /// Asks once about the files that turned out not to fit in the trash.
    fn ended(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let deletion = self.deletion.read(cx);
        let refused = !deletion.without_trash().is_empty();
        self.done = deletion.run().map(|run| Arc::new(run.logged()));
        self.spent |= std::mem::take(&mut self.started) && self.done.is_some();
        let summary = self.done.as_ref().map(|done| done.summary()).unwrap_or_default();
        self.only_left = summary.failed() > 0;
        cx.notify();
        if refused && !self.asked && summary.open.files == 0 {
            self.ask_forever(window, cx);
        }
    }

    fn ask_forever(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asked = true;
        let deletion = self.deletion.read(cx);
        let Some(run) = deletion.run().cloned() else { return };
        let files = deletion.without_trash();
        let mut text = Vec::new();
        for side in Side::BOTH {
            let here: Vec<_> = files.iter().copied().filter(|&i| run.steps()[i].file().side == side).collect();
            if !here.is_empty() {
                let total = total(run.steps(), &here);
                text.push(place_text("run-refused-text", &run.head().scope, side, total, cx));
            }
        }
        text.extend([t(cx, "run-forever-copies"), t(cx, "run-checks")]);
        let agree = count_text("run-forever-agree", files.len(), cx);
        let deletion = self.deletion.clone();
        confirm(t(cx, "run-refused-title"), text, agree, true, window, cx, move |cx| {
            let agreed = files.iter().copied().collect();
            deletion.update(cx, |deletion, cx| deletion.work(agreed, cx));
        });
    }

    fn render_plan(&mut self, order: Order, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let plan = order.plan.clone();
        let two = matches!(order.scope, Scope::Two { .. });
        let (mut trash, mut forever) = (Total::default(), Total::default());
        for side in Side::BOTH {
            let total = plan.deleted(side);
            if total.files > 0 {
                *if has_trash(&order, side) { &mut trash } else { &mut forever } += total;
            }
        }
        let untouched = plan.untouched().len();
        let open = plan.untouched().iter().filter(|what| matches!(what, Untouched::Open(_))).count();
        let mut totals = vec![figure("plan-trash", trash.files, format::size(trash.bytes, cx), cx)];
        if forever.files > 0 {
            totals.insert(0, figure("plan-forever", forever.files, format::size(forever.bytes, cx), cx));
        }
        for (kind, id) in [(Kind::Copy, "plan-copy"), (Kind::Move, "plan-move")] {
            let total: Total = Side::BOTH.into_iter().map(|side| plan.transferred(side, kind)).sum();
            if total.files > 0 {
                totals.push(figure(id, total.files, format::size(total.bytes, cx), cx));
            }
        }
        totals.push(figure("plan-untouched", untouched, count_text("plan-open", open, cx), cx));

        let (deleted, transferred) = (plan.deletions().len(), plan.transfers().len());
        let planned = deleted + transferred;
        // The last one of its kind can be gone since.
        if transferred == 0 && self.show == Show::Transferred {
            self.show = Show::All;
        }
        let (first, count) = match self.show {
            Show::All => (0, planned + untouched),
            Show::Deleted => (0, deleted),
            Show::Transferred => (deleted, transferred),
            Show::Untouched => (planned, untouched),
        };
        let mut filters = vec![
            ("show-all", "plan-show-all", Show::All, planned + untouched),
            ("show-deleted", "plan-show-deleted", Show::Deleted, deleted),
            ("show-untouched", "plan-show-untouched", Show::Untouched, untouched),
        ];
        if transferred > 0 {
            filters.insert(2, ("show-transferred", "plan-show-transferred", Show::Transferred, transferred));
        }
        let filters = self.render_filters(filters, cx);
        let has_trash = Side::BOTH.map(|side| has_trash(&order, side));
        let rows = {
            let plan = plan.clone();
            move |i, cx: &App| plan_row(&plan, has_trash, first + i, cx)
        };
        let list = if planned + untouched == 0 {
            div().flex_1().text_color(theme.muted_foreground).child(t(cx, "plan-nothing")).into_any_element()
        } else {
            file_list::render(t(cx, "plan-column-what"), count, two, &self.scroll, cx, rows)
        };
        let banner = t(cx, "plan-banner");
        self.frame(cx)
            .child(
                div()
                    .id("dry-run-banner")
                    .role(Role::Note)
                    .test_support()
                    .aria_label(banner.clone())
                    .px_4()
                    .py_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.secondary)
                    .child(banner),
            )
            .child(div().flex().flex_wrap().gap_8().children(totals))
            .child(filters)
            .child(list)
            .child(
                footer(cx)
                    .child(
                        Button::new("plan-save")
                            .outline()
                            .icon(IconName::Save)
                            .label(t(cx, "plan-save"))
                            .disabled(planned + untouched == 0)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let rows = (0..planned + untouched).filter_map(|i| plan_row(&plan, has_trash, i, cx));
                                let table = file_list::table(t(cx, "plan-column-what"), rows.collect(), two, cx);
                                export::save(t(cx, "plan-file-name"), table, cx);
                            })),
                    )
                    .child(
                        Button::new("plan-run")
                            .primary()
                            .label(t(cx, "plan-run"))
                            .disabled(planned == 0)
                            .on_click(cx.listener(|this, _, window, cx| this.ask(window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_filters(&self, filters: Vec<(&'static str, &str, Show, usize)>, cx: &mut Context<Self>) -> AnyElement {
        let shows: Vec<_> = filters.iter().map(|&(id, _, show, _)| (id, show)).collect();
        let filters = filters.into_iter().map(|(id, key, show, count)| Filter {
            id,
            label: count_text(key, count, cx),
            chosen: show == self.show,
        });
        let filters = filters.collect();
        let this = cx.entity();
        file_list::render_filters(filters, cx, move |id, cx| {
            this.update(cx, |this, cx| {
                if let Some((_, show)) = shows.iter().find(|(known, _)| *known == id) {
                    this.show = *show;
                    this.scroll.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
                    cx.notify();
                }
            });
        })
    }

    /// While files are changed.
    fn render_working(&self, cx: &mut Context<Self>) -> AnyElement {
        let deletion = self.deletion.read(cx);
        let stopping = deletion.is_stopping();
        let Some(run) = deletion.run() else {
            return self.frame(cx).child(status("run-status", t(cx, "run-preparing"))).into_any_element();
        };
        let summary = run.summary();
        let (all, open) = (run.steps().len(), summary.open.files);
        let done = all - open;
        let text =
            t_args(cx, "run-progress", &[("done", &format::number(done, cx)), ("total", &format::number(all, cx))]);
        let failed = summary.failed();
        let left = (failed > 0).then(|| count_text("run-left-so-far", failed, cx));
        let title = t(cx, if stopping { "run-stopping" } else { "run-working" });
        self.frame(cx)
            .child(div().text_xl().font_weight(FontWeight::BOLD).child(title.clone()))
            .child(
                Progress::new("run-progress").value(done as f32 / all.max(1) as f32 * 100.).accessibility_label(title),
            )
            .child(status("run-status", text))
            .children(left.map(|left| div().child(left)))
            .child(div().text_color(cx.theme().muted_foreground).child(t(cx, "run-keep-open")))
            .child(
                div().child(
                    Button::new("run-stop")
                        .outline()
                        .icon(IconName::CircleStop)
                        .label(t(cx, "run-stop"))
                        .disabled(stopping)
                        .on_click(
                            cx.listener(|this, _, _, cx| this.deletion.update(cx, |deletion, cx| deletion.stop(cx))),
                        ),
                ),
            )
            .into_any_element()
    }

    /// After files were changed, or could not be.
    fn render_ended(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let deletion = self.deletion.read(cx);
        let error = deletion.problem().cloned().map(|error| problem("run-problem", error, cx));
        let without_trash = deletion.without_trash().len();
        let Some(done) = self.done.clone() else {
            let title = t(cx, "run-not-started");
            return self
                .frame(cx)
                .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
                .children(error)
                .child(div().child(self.back_button(cx)))
                .into_any_element();
        };
        let open = done.summary().open.files;
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_3()
            .children((without_trash > 0).then(|| {
                Button::new("run-forever")
                    .danger()
                    .label(count_text("run-forever-ask", without_trash, cx))
                    .on_click(cx.listener(|this, _, window, cx| this.ask_forever(window, cx)))
            }))
            .children((open > 0).then(|| {
                Button::new("run-go-on").primary().label(count_text("run-go-on", open, cx)).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.deletion.update(cx, |deletion, cx| deletion.work(HashSet::new(), cx));
                    },
                ))
            }))
            .children((self.search.is_some() && !self.spent).then(|| self.back_button(cx)))
            .child(
                Button::new("run-new-search")
                    .outline()
                    .label(t(cx, "search-new"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SearchAgain))),
            );
        let this = cx.entity();
        let content = render_done(&done, self.only_left, &self.scroll, error, buttons, cx, move |only_left, cx| {
            this.update(cx, |this, cx| {
                this.only_left = only_left;
                cx.notify();
            });
        });
        self.frame(cx).children(content).into_any_element()
    }

    /// Leads back to the dry run after a run that was not about it.
    fn back_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("run-back")
            .outline()
            .label(t(cx, "run-back"))
            .on_click(cx.listener(|this, _, _, cx| this.deletion.update(cx, |deletion, cx| deletion.clear(cx))))
    }

    fn frame(&self, _: &App) -> gpui_kit::Div {
        div().flex_1().min_h_0().px_8().py_5().flex().flex_col().gap_5()
    }
}

impl Render for DryRunPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let deletion = self.deletion.read(cx);
        if deletion.is_busy() {
            return self.render_working(cx);
        }
        if deletion.run().is_some() || deletion.problem().is_some() {
            return self.render_ended(cx);
        }
        match self.order(cx) {
            Some(order) => self.render_plan(order, cx),
            None => {
                let (title, purpose) = (t(cx, "step-dry-run"), t(cx, "step-dry-run-purpose"));
                empty(IconName::ListChecks, title, purpose, t(cx, "found-no-search"), cx).into_any_element()
            }
        }
    }
}

/// Whether files of this side go to a trash.
fn has_trash(order: &Order, side: Side) -> bool {
    order.search.storage(side).is_some_and(|storage| storage.has_trash())
}

/// Whether a file belongs to others.
fn is_shared(order: &Order, step: &Planned) -> bool {
    order.search.storage(step.file().side).is_some_and(|storage| storage.shared(&step.file().entry))
}

/// The positions of the steps for which this is true.
fn concerned(steps: &[Planned], is: impl Fn(&Planned) -> bool) -> Vec<usize> {
    steps.iter().enumerate().filter(|(_, step)| is(step)).map(|(i, _)| i).collect()
}

fn total(steps: &[Planned], files: &[usize]) -> Total {
    files.iter().map(|&i| steps[i].file().entry.size).collect()
}

/// A text with a number of files in it.
pub(super) fn count_text(key: &str, count: usize, cx: &App) -> SharedString {
    t_args(cx, key, &[("count", &count.to_string())])
}

/// A text about files at a place.
fn place_text(key: &str, scope: &Scope, side: Side, total: Total, cx: &App) -> SharedString {
    let place = place_of(scope, side).map(|place| format::place(place, cx)).unwrap_or_default();
    t_args(cx, key, &[("count", &total.files.to_string()), ("size", &format::size(total.bytes, cx)), ("name", &place)])
}

/// How long files can be taken back out of the trash of this place, and where.
pub(super) fn retention(scope: &Scope, side: Side, cx: &App) -> Option<SharedString> {
    let key = match place_of(scope, side)? {
        Place::Local { .. } => "run-trash-local",
        Place::OneDrive { account, .. } => {
            match accounts::list(cx).into_iter().find(|known| known.id == *account)?.kind {
                AccountKind::Personal => "run-trash-personal",
                AccountKind::Business => "run-trash-business",
            }
        }
    };
    Some(t(cx, key))
}

/// Asks before files are changed. Enter alone does not agree, because "Cancel" has
/// the focus.
fn confirm(
    title: SharedString,
    text: Vec<SharedString>,
    agree: SharedString,
    forever: bool,
    window: &mut Window,
    cx: &mut App,
    go_on: impl Fn(&mut App) + 'static,
) {
    let go_on = std::rc::Rc::new(go_on);
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let go_on = go_on.clone();
        let label = text.join("\n");
        let text = text.iter().map(|text| div().child(text.clone()));
        let text = div().id("question").role(Role::Note).test_support().aria_label(label).children(text);
        dialog
            .confirm()
            .width(px(540.))
            .title(title.clone())
            .description(text.flex().flex_col().gap_3())
            .ok_text(agree.clone())
            .ok_variant(if forever { ButtonVariant::Danger } else { ButtonVariant::Primary })
            .cancel_text(t(cx, "cancel"))
            .on_ok(move |_, _, cx| {
                go_on(cx);
                true
            })
    });
}

/// A number with what it counts.
pub(super) fn figure(id: &'static str, count: usize, details: SharedString, cx: &App) -> AnyElement {
    let number = format::number(count, cx);
    let label = t(cx, id);
    div()
        .id(id)
        .role(Role::Group)
        .test_support()
        .aria_label(format!("{number} {label}. {details}"))
        .min_w(px(180.))
        .child(div().text_3xl().font_weight(FontWeight::BOLD).child(number))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(details))
        .into_any_element()
}

/// Something that changes while the user looks at it.
fn status(id: &'static str, text: SharedString) -> impl IntoElement {
    div().id(id).role(Role::Status).test_support().aria_label(text.clone()).child(text)
}

/// The buttons at the end of the page.
pub(super) fn footer(cx: &App) -> gpui_kit::Div {
    div().flex().flex_wrap().justify_between().gap_3().pt_4().border_t_1().border_color(cx.theme().border)
}

/// A line of the plan: first what goes, then what is transferred, then what stays
/// as it is.
fn plan_row(plan: &Plan, has_trash: [bool; 2], i: usize, cx: &App) -> Option<Row> {
    let steps = plan.deletions();
    if let Some(step) = steps.get(i) {
        let file = step.file();
        let trash = has_trash[usize::from(file.side == Side::Target)];
        return Some(Row {
            what: t(cx, if trash { "plan-what-trash" } else { "plan-what-forever" }),
            tone: if trash { Tone::Plain } else { Tone::Alarming },
            side: file.side,
            path: file.entry.path.clone(),
            size: Some(file.entry.size),
            stays: copies(step.stays()),
            why: by(step.by(), cx),
        });
    }
    let i = i - steps.len();
    if let Some(transfer) = plan.transfers().get(i) {
        let file = transfer.file();
        // The original of a move has to go, too.
        let forever = transfer.kind() == Kind::Move && !has_trash[usize::from(file.side == Side::Target)];
        let what = if transfer.kind() == Kind::Copy { "plan-what-copy" } else { "plan-what-move" };
        let mut why = missing_text(file.side, &file.entry.path, transfer.to(), cx);
        if forever {
            why = format!("{why}. {}", t(cx, "plan-why-move-forever")).into();
        }
        return Some(Row {
            what: t(cx, what),
            tone: if forever { Tone::Alarming } else { Tone::Plain },
            side: file.side,
            path: file.entry.path.clone(),
            size: Some(file.entry.size),
            stays: Stays::Copies { side: file.side.other(), path: transfer.to().to_owned(), more: 0 },
            why,
        });
    }
    let (first, count, why) = match plan.untouched().get(i - plan.transfers().len())? {
        Untouched::Open(files) => (files.first()?, files.len(), "plan-why-open"),
        Untouched::SameFile(files) => (files.first()?, files.len(), "plan-why-same-file"),
        Untouched::Unconfirmed(files) => (files.first()?, files.len(), "plan-why-unconfirmed"),
        Untouched::Unchecked(side, unchecked) => {
            return Some(Row {
                what: t(cx, "plan-what-untouched"),
                tone: Tone::Quiet,
                side: *side,
                path: unchecked.path.clone(),
                size: None,
                stays: Stays::Text(t(cx, "plan-stays-unchanged")),
                why: format::reason(&unchecked.reason, cx),
            });
        }
    };
    Some(Row {
        what: t(cx, "plan-what-untouched"),
        tone: Tone::Quiet,
        side: first.side,
        path: first.entry.path.clone(),
        size: Some(first.entry.size),
        stays: Stays::Text(count_text("plan-stays-all", count, cx)),
        why: t(cx, why),
    })
}

/// Who decided that a file goes.
pub(super) fn by(by: By, cx: &App) -> SharedString {
    t(cx, if by == By::Rule { "plan-by-rule" } else { "plan-by-user" })
}

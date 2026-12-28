//! The logs of all runs, and what came of one.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::{Entity, EventEmitter, Task, UniformListScrollHandle};
use unikat_core::compare::{Step as Planned, Total};
use unikat_core::place::{Scope, Side};
use unikat_core::run::log::{self, Entry, Logged, Logs};
use unikat_core::run::{Outcome, State, Way, Why};

use super::dry_run::{by, count_text, figure, footer, retention};
use super::file_list::{self, Filter, Row, Stays, copies, missing_text, state_text};
use super::*;
use crate::controls::problem;
use crate::deletion::{Deletion, Ended, describe, logs_folder};
use crate::i18n::t_args;
use crate::{export, format};

/// The user wants to go on with a run that ended early.
pub struct Resume(pub Arc<Logged>);

enum Open {
    Loading(#[allow(dead_code)] Task<()>),
    Log(Arc<Logged>),
    Failed(SharedString),
}

pub struct LogsPage {
    deletion: Entity<Deletion>,
    /// `None` until they are read.
    list: Option<Result<Logs, SharedString>>,
    open: Option<Open>,
    only_left: bool,
    scroll: UniformListScrollHandle,
    reading: Task<()>,
}

impl EventEmitter<Resume> for LogsPage {}

impl LogsPage {
    pub fn new(deletion: Entity<Deletion>, cx: &mut Context<Self>) -> Self {
        cx.observe(&deletion, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&deletion, |this, _, _: &Ended, cx| this.reload(cx)).detach();
        Self {
            deletion,
            list: None,
            open: None,
            only_left: false,
            scroll: UniformListScrollHandle::new(),
            reading: Task::ready(()),
        }
    }

    /// Reads the list again and shows it.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        let folder = logs_folder(cx);
        let read = cx.background_spawn(async move { log::list(&folder?) });
        self.reading = cx.spawn(async move |this, cx| {
            let list = read.await;
            this.update(cx, |this, cx| {
                this.list = Some(list.map_err(|error| describe(&error, cx)));
                cx.notify();
            })
            .ok(); // the window is closed
        });
        cx.notify();
    }

    fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async move { log::read(&path) });
        self.open = Some(Open::Loading(cx.spawn(async move |this, cx| {
            let log = read.await;
            this.update(cx, |this, cx| {
                this.open = Some(match log {
                    Ok(log) => {
                        this.only_left = log.summary().failed() > 0;
                        Open::Log(Arc::new(log))
                    }
                    Err(error) => Open::Failed(describe(&error, cx)),
                });
                cx.notify();
            })
            .ok(); // the window is closed
        })));
        cx.notify();
    }

    fn render_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let note = |key| div().text_color(muted).child(t(cx, key)).into_any_element();
        let logs = match &self.list {
            None => return vec![note("log-reading")],
            Some(Err(error)) => return vec![problem("logs-problem", error.clone(), cx)],
            Some(Ok(logs)) => logs,
        };
        let mut items = vec![note(if logs.entries.is_empty() { "logs-none" } else { "logs-purpose" })];
        for (i, (path, details)) in logs.unreadable.iter().enumerate() {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            let text = t_args(cx, "log-unreadable", &[("file", &file), ("details", details)]);
            items.push(problem(format!("log-unreadable-{i}"), text, cx));
        }
        let rows = logs.entries.iter().enumerate().map(|(i, entry)| self.render_entry(i, entry, cx));
        items.push(div().flex().flex_col().gap_1().children(rows.collect::<Vec<_>>()).into_any_element());
        items
    }

    fn render_entry(&self, i: usize, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let title = title(&entry.head.scope, cx);
        let date = format::date_time(entry.head.started, cx);
        let result = match entry.rest {
            None => t(cx, "log-interrupted"),
            Some((_, summary)) => {
                let counts = [
                    ("log-count-deleted", summary.trashed.files + summary.forever.files),
                    ("log-count-copied", summary.copied.files),
                    ("log-count-moved", summary.moved.files),
                    ("log-count-left", summary.failed()),
                    ("log-count-open", summary.open.files),
                ];
                let parts = counts.into_iter().filter(|(_, count)| *count > 0);
                parts.map(|(key, count)| count_text(key, count, cx)).collect::<Vec<_>>().join(", ").into()
            }
        };
        let path = entry.path.clone();
        let alarming = entry.rest.is_none();
        div()
            .id(SharedString::from(format!("log-{i}")))
            .pressable(cx)
            .role(Role::Link)
            .test_support()
            .aria_label(format!("{date}. {title}. {result}"))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(theme.radius)
            .cursor_pointer()
            .hover(|el| el.bg(theme.secondary))
            .child(Icon::new(IconName::FileText).flex_none().text_color(theme.muted_foreground))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(date)),
            )
            .child(div().flex_none().when(alarming, |el| el.text_color(theme.danger)).child(result))
            .on_click(cx.listener(move |this, _, _, cx| this.open(path.clone(), cx)))
    }

    fn render_open(&self, open: &Open, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let back = div()
            .child(
                Button::new("log-back")
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .label(t(cx, "log-back"))
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
            .into_any_element();
        let log = match open {
            Open::Loading(_) => return vec![back, div().child(t(cx, "log-reading")).into_any_element()],
            Open::Failed(error) => return vec![back, problem("log-problem", error.clone(), cx)],
            Open::Log(log) => log,
        };
        let error = log
            .error
            .as_ref()
            .map(|error| problem("log-error", t_args(cx, "log-ended-early", &[("details", error)]), cx));
        let left = log.summary().open.files;
        let go_on = (left > 0).then(|| {
            let log = log.clone();
            Button::new("log-go-on")
                .primary()
                .label(count_text("run-go-on", left, cx))
                .disabled(self.deletion.read(cx).is_busy())
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Resume(log.clone()))))
        });
        let this = cx.entity();
        let buttons = div().children(go_on);
        let content = render_done(log, self.only_left, &self.scroll, error, buttons, cx, move |only_left, cx| {
            this.update(cx, |this, cx| {
                this.only_left = only_left;
                cx.notify();
            });
        });
        [back].into_iter().chain(content).collect()
    }
}

impl Render for LogsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.open {
            Some(open) => self.render_open(open, cx),
            None => self.render_list(cx),
        };
        div().size_full().px_8().py_5().flex().flex_col().gap_4().child(heading(t(cx, "logs-title"))).children(content)
    }
}

/// The places a run was about.
fn title(scope: &Scope, cx: &App) -> SharedString {
    match scope {
        Scope::Two { source, target } => {
            format!("{} – {}", format::place(source, cx), format::place(target, cx)).into()
        }
        Scope::One(place) => format::place(place, cx),
    }
}

/// What came of a run, for the dry run and the logs: the result, where files
/// can be taken back, and the list.
pub(super) fn render_done(
    log: &Arc<Logged>,
    only_left: bool,
    scroll: &UniformListScrollHandle,
    error: Option<AnyElement>,
    buttons: impl IntoElement,
    cx: &mut App,
    choose: impl Fn(bool, &mut App) + Clone + 'static,
) -> Vec<AnyElement> {
    let theme = cx.theme().clone();
    let summary = log.summary();
    let two = matches!(log.head.scope, Scope::Two { .. });
    let result = match (log.ended, summary.open.files, summary.failed()) {
        (None, ..) => t(cx, "log-result-interrupted"),
        (_, 0, 0) => t(cx, "log-result-done"),
        (_, 0, left) => count_text("log-result-but", left, cx),
        (_, open, _) => count_text("log-result-open", open, cx),
    };
    let times = match log.ended {
        Some(ended) => t_args(
            cx,
            "log-times",
            &[
                ("name", &title(&log.head.scope, cx)),
                ("started", &format::date_time(log.head.started, cx)),
                ("ended", &format::date_time(ended, cx)),
            ],
        ),
        None => t_args(
            cx,
            "log-started",
            &[("name", &title(&log.head.scope, cx)), ("started", &format::date_time(log.head.started, cx))],
        ),
    };
    let size = |total: Total, cx: &App| format::size(total.bytes, cx);
    let mut figures = Vec::new();
    for (id, total) in [
        ("log-trashed-total", summary.trashed),
        ("log-deleted-total", summary.forever),
        ("log-copied-total", summary.copied),
        ("log-moved-total", summary.moved),
        ("log-stayed-total", summary.stayed),
        ("log-left-total", summary.left),
        ("log-open-total", summary.open),
    ] {
        if total.files > 0 {
            figures.push(figure(id, total.files, size(total, cx), cx));
        }
    }
    // Where to look for what is in a trash.
    let hints = Side::BOTH.into_iter().filter_map(|side| {
        let trashed = |state: &State| state.went() == Some(Way::Trash);
        let any = log.steps.iter().zip(&log.states).any(|(step, state)| step.file().side == side && trashed(state));
        any.then(|| retention(&log.head.scope, side, cx)).flatten()
    });
    let mut hints: Vec<_> = hints.collect();
    hints.dedup();

    let shown: Arc<[usize]> = (0..log.steps.len()).filter(|&i| !only_left || !log.states[i].is_done()).collect();
    let not_done = summary.failed() + summary.open.files;
    let filters = vec![
        Filter { id: "log-show-all", label: count_text("plan-show-all", log.steps.len(), cx), chosen: !only_left },
        Filter { id: "log-show-left", label: count_text("log-show-left", not_done, cx), chosen: only_left },
    ];
    let filters = file_list::render_filters(filters, cx, move |id, cx| choose(id == "log-show-left", cx));
    let rows = {
        let (log, shown) = (log.clone(), shown.clone());
        move |i: usize, cx: &App| log_row(&log, *shown.get(i)?, cx)
    };
    let list = file_list::render(t(cx, "log-column-what"), shown.len(), two, scroll, cx, rows);
    let save = {
        let log = log.clone();
        Button::new("log-save").outline().icon(IconName::Save).label(t(cx, "log-save")).on_click(move |_, _, cx| {
            let rows = (0..log.steps.len()).filter_map(|i| log_row(&log, i, cx)).collect();
            let table = file_list::table(t(cx, "log-column-what"), rows, two, cx);
            export::save(t(cx, "log-file-name"), table, cx);
        })
    };
    let head = div()
        .child(
            div()
                .id("log-result")
                .role(Role::Status)
                .test_support()
                .aria_label(result.clone())
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(result),
        )
        .child(div().text_color(theme.muted_foreground).child(times));
    [head.into_any_element()]
        .into_iter()
        .chain(error)
        .chain([div().flex().flex_wrap().gap_8().children(figures).into_any_element()])
        .chain(hints.into_iter().map(|hint| div().text_color(theme.muted_foreground).child(hint).into_any_element()))
        .chain([filters, list, footer(cx).child(save).child(buttons).into_any_element()])
        .collect()
}

fn log_row(log: &Logged, i: usize, cx: &App) -> Option<Row> {
    let (step, state) = (log.steps.get(i)?, log.states.get(i)?);
    let (what, tone, why) = state_text(step, state, cx);
    let file = step.file();
    let (stays, planned) = match step {
        Planned::Delete(deletion) => {
            let stays = match state {
                State::Done(Outcome::Left(Why::NoCopy)) => Stays::Text(t(cx, "plan-stays-unchanged")),
                _ => copies(deletion.stays()),
            };
            (stays, by(deletion.by(), cx))
        }
        Planned::Transfer(transfer) => {
            let to = state.copy().map_or(transfer.to(), |copy| &copy.path);
            let stays = match state {
                State::Done(Outcome::Left(_)) => Stays::Text(t(cx, "plan-stays-unchanged")),
                _ => Stays::Copies { side: file.side.other(), path: to.to_owned(), more: 0 },
            };
            (stays, missing_text(file.side, &file.entry.path, to, cx))
        }
    };
    let why = match step {
        _ if why.is_empty() => planned,
        // The name of the copy has to be known, too.
        Planned::Transfer(_) if state.is_done() => format!("{why}. {planned}").into(),
        _ => why,
    };
    Some(Row { what, tone, side: file.side, path: file.entry.path.clone(), size: Some(file.entry.size), stays, why })
}

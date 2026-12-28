//! The run that deletes, copies and moves files, for the whole window.
//!
//! There is one at a time. It goes on whatever page is open, and it is not
//! called off when a view goes: [`Deletion::stop`] lets it end properly.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext, AsyncApp, Context, EventEmitter, SharedString, Task, WeakEntity};
use unikat_core::compare::Plan;
use unikat_core::place::Scope;
use unikat_core::rules::RuleSet;
use unikat_core::run::{Run, State, log};
use unikat_core::{Error, Result, compare};

use crate::i18n::{t, t_args};
use crate::settings_file::SettingsFile;
use crate::{accounts, background, toast};

/// How often the window shows how far the run is.
const TICK: Duration = Duration::from_millis(200);

/// What is to be done, from the search that found it.
#[derive(Clone)]
pub struct Order {
    pub search: Arc<compare::Search>,
    pub scope: Scope,
    pub rules: RuleSet,
    pub plan: Arc<Plan>,
}

/// The run ended, for now.
pub struct Ended;

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    /// Nothing is changed yet. Dropping the task calls it off.
    Preparing(#[allow(dead_code)] Task<()>),
    Working(#[allow(dead_code)] Task<()>),
}

#[derive(Default)]
pub struct Deletion {
    run: Option<Arc<Run>>,
    phase: Phase,
    stopping: bool,
    /// Why the last run did not start or ended early.
    problem: Option<SharedString>,
    /// An update is being installed, which ends Unikat.
    held: bool,
}

impl EventEmitter<Ended> for Deletion {}

impl Deletion {
    /// The run that works or worked last. Its log is in the folder with the
    /// others.
    pub fn run(&self) -> Option<&Arc<Run>> {
        self.run.as_ref()
    }

    /// Whether files are changed right now, or are about to be.
    pub fn is_busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    /// Whether the user stopped the run and it still has to finish the files
    /// it is at.
    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    /// Keeps a run from starting while an update is installed.
    pub fn set_held(&mut self, held: bool) {
        self.held = held;
    }

    /// Whether a run can start now. If not, the user hears why.
    pub fn can_start(&self, cx: &mut App) -> bool {
        if self.held {
            toast::error(t(cx, "run-update-first"), cx);
        }
        !self.held && !self.is_busy()
    }

    pub fn problem(&self) -> Option<&SharedString> {
        self.problem.as_ref()
    }

    /// The files the trash did not take, by position in [`Run::steps`].
    pub fn without_trash(&self) -> Vec<usize> {
        let states = self.run.as_ref().map(|run| run.states()).unwrap_or_default();
        let refused = |(i, state): (usize, State)| state.has_no_trash().then_some(i);
        states.into_iter().enumerate().filter_map(refused).collect()
    }

    /// Does what was ordered. The files in `agreed` go for good if there is
    /// no trash: the user was told about exactly these.
    pub fn start(&mut self, order: Order, agreed: HashSet<usize>, cx: &mut Context<Self>) {
        let folder = logs_folder(cx);
        self.prepare(
            async move { Run::new(&order.search, order.scope, order.rules, &order.plan, folder?).await },
            agreed,
            cx,
        );
    }

    /// Goes on with the run of a log that ended early. `prepare` opens its
    /// places again.
    pub fn resume(&mut self, prepare: impl Future<Output = Result<Run>> + Send + 'static, cx: &mut Context<Self>) {
        self.prepare(prepare, HashSet::new(), cx);
    }

    fn prepare(
        &mut self,
        prepare: impl Future<Output = Result<Run>> + Send + 'static,
        agreed: HashSet<usize>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_start(cx) {
            return;
        }
        (self.run, self.problem, self.stopping) = (None, None, false);
        let run = background::run(prepare);
        self.phase = Phase::Preparing(cx.spawn(async move |this, cx| {
            let run = run.await;
            this.update(cx, |this, cx| match run {
                Ok(run) => {
                    this.run = Some(Arc::new(run));
                    this.phase = Phase::Idle;
                    this.work(agreed, cx);
                }
                Err(error) => this.end(Err(error), cx),
            })
            .ok(); // the window is closed, and nothing was changed
        }));
        cx.notify();
    }

    /// Goes on with what is still to be done in the run. For `agreed`, see
    /// [`Self::start`].
    pub fn work(&mut self, agreed: HashSet<usize>, cx: &mut Context<Self>) {
        let Some(run) = self.run.clone().filter(|_| self.can_start(cx)) else { return };
        (self.problem, self.stopping) = (None, false);
        tracing::info!(files = run.steps().len(), "working on files");
        let work = background::run(async move { run.work(agreed, &|_| {}).await });
        self.phase = Phase::Working(cx.spawn(async move |this, cx| {
            let ticking = cx.spawn({
                let this = this.clone();
                async move |cx| tick(this, cx).await
            });
            let result = work.await;
            drop(ticking);
            this.update(cx, |this, cx| this.end(result, cx)).ok(); // the window is closed
        }));
        cx.notify();
    }

    fn end(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            tracing::warn!(%error, "a run ended early");
            self.problem = Some(describe(&error, cx));
        }
        (self.phase, self.stopping) = (Phase::Idle, false);
        cx.emit(Ended);
        cx.notify();
    }

    /// Lets the run end once the files it is at are done. One that is still
    /// being prepared ends at once.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if matches!(self.phase, Phase::Preparing(_)) {
            return self.end(Ok(()), cx);
        }
        if let (Phase::Working(_), Some(run)) = (&self.phase, &self.run) {
            run.stop();
            self.stopping = true;
            cx.notify();
        }
    }

    /// Forgets the run, for the next one. Its log stays.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if !self.is_busy() {
            *self = Self { held: self.held, ..Self::default() };
            cx.notify();
        }
    }
}

/// Shows how far the run is, until it is dropped.
async fn tick(this: WeakEntity<Deletion>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(TICK).await;
        if this.update(cx, |_, cx| cx.notify()).is_err() {
            return; // the window is closed
        }
    }
}

/// The folder with the logs.
pub fn logs_folder(cx: &App) -> Result<PathBuf> {
    let folder = cx.try_global::<SettingsFile>().and_then(SettingsFile::folder);
    let folder = folder.ok_or_else(|| Error::Log("there is no folder for it".into()))?;
    Ok(folder.join(log::FOLDER))
}

/// Says once whether the last run was interrupted. Needs a window to show it in.
pub fn report_interrupted(cx: &mut App) {
    let folder = logs_folder(cx);
    let read = cx.background_spawn(async move { log::list(&folder?) });
    cx.spawn(async move |cx| {
        let logs = read.await;
        cx.update(|cx| match logs {
            Ok(logs) if logs.entries.first().is_some_and(|log| log.rest.is_none()) => {
                toast::error(t(cx, "logs-interrupted"), cx);
            }
            Ok(_) => {}
            Err(error) => toast::error(describe(&error, cx), cx),
        });
    })
    .detach();
}

/// Why a run did not start or ended, in words.
pub fn describe(error: &Error, cx: &App) -> SharedString {
    match error {
        Error::Synced => t(cx, "run-synced"),
        Error::Log(details) => t_args(cx, "run-log-failed", &[("details", details)]),
        Error::Full(file) => t_args(cx, "run-full", &[("file", file)]),
        Error::Away => t_args(cx, "run-place-failed", &[("details", &error.to_string())]),
        Error::Io(details) => t_args(cx, "run-place-failed", &[("details", &details.to_string())]),
        error => accounts::describe(error, cx),
    }
}

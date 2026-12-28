//! A search that runs or has run, with what the user decided about its
//! result.
//!
//! Every page about a search reads from its [`SearchRun`] and observes it.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::{App, Context, SharedString, Task};
use unikat_core::compare::{self, By, Choice, Comparison, FileId, Judging, Kind, State, Total};
use unikat_core::onedrive::{self, Account, OneDrive};
use unikat_core::place::{Place, Scope, Side, SyncedFolder};
use unikat_core::rules::RuleSet;
use unikat_core::run::Run;
use unikat_core::run::log::Logged;
use unikat_core::storage::Storage;
use unikat_core::storage::local::LocalStorage;
use unikat_core::{Error, Result};

use crate::i18n::t_args;
use crate::main_window::Search;
use crate::{accounts, background, toast};

/// How long the places may take to open. A network drive that is gone can
/// otherwise block for minutes.
const PATIENCE: Duration = Duration::from_secs(30);

/// How often the page follows the progress.
const TICK: Duration = Duration::from_millis(100);

/// How far a search is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    /// How many files were found, the source first.
    pub listed: [usize; 2],
    /// How much was read, and how much there is to read. `None` while files
    /// are still searched for.
    pub compared: Option<(Total, Total)>,
    /// Whether one place is synchronized with the other, so that nothing can
    /// be deleted.
    pub synced: bool,
}

impl Progress {
    fn add(&mut self, progress: compare::Progress) {
        match progress {
            compare::Progress::Listed { side, files } => {
                self.listed[usize::from(side == Side::Target)] = files;
            }
            compare::Progress::Compared { done, of } => self.compared = Some((done, of)),
        }
    }
}

/// Where the work in the background says how far it is.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Progress>>);

impl Shared {
    fn update(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner));
    }

    fn get(&self) -> Progress {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The result of a search.
pub struct Finished {
    /// Files are deleted through the storages of this search and no others.
    pub search: Arc<compare::Search>,
    pub comparison: Comparison,
}

enum Phase {
    Searching,
    /// The search could not start, for this reason.
    Failed(SharedString),
    Finished(Box<Finished>),
}

pub struct SearchRun {
    setup: Search,
    phase: Phase,
    progress: Progress,
    /// What runs in the background: the search, or reading what is compared
    /// byte by byte. Dropping it calls it off.
    work: Option<Task<()>>,
    /// Counts the results: the first one and the one after comparing byte by
    /// byte.
    results: usize,
    /// How often the user said which folders belong together.
    pairings: usize,
    locked: bool,
}

impl SearchRun {
    /// Starts to search. It goes on until this is dropped.
    pub fn start(setup: Search, cx: &mut Context<Self>) -> Self {
        let shared = Shared::default();
        let (scope, rules) = (setup.scope.clone(), setup.rules.clone());
        let (onedrive, accounts) = (accounts::onedrive(cx), accounts::list(cx));
        let progress = shared.clone();
        let work = cx.spawn(async move |this, cx| {
            let result = search(scope, rules, onedrive, accounts, progress).await;
            this.update(cx, |this, cx| this.finish(result, cx)).ok(); // nobody waits for it any more
        });
        let work = follow(shared, work, cx);
        Self {
            setup,
            phase: Phase::Searching,
            progress: Progress::default(),
            work: Some(work),
            results: 0,
            pairings: 0,
            locked: false,
        }
    }

    /// A search that is over already, with its result.
    pub fn over(setup: Search, finished: Finished) -> Self {
        Self {
            setup,
            phase: Phase::Finished(Box::new(finished)),
            progress: Progress::default(),
            work: None,
            results: 1,
            pairings: 0,
            locked: false,
        }
    }

    /// What was searched, and by which rules.
    pub fn setup(&self) -> &Search {
        &self.setup
    }

    /// The place on a side, if there is one.
    pub fn place(&self, side: Side) -> Option<&Place> {
        match (&self.setup.scope, side) {
            (Scope::Two { source, .. }, Side::Source) => Some(source),
            (Scope::Two { target, .. }, Side::Target) => Some(target),
            (Scope::One(place), Side::Source) => Some(place),
            (Scope::One(_), Side::Target) => None,
        }
    }

    pub fn progress(&self) -> Progress {
        self.progress
    }

    pub fn is_searching(&self) -> bool {
        matches!(self.phase, Phase::Searching)
    }

    /// Why the search could not start.
    pub fn failure(&self) -> Option<&SharedString> {
        match &self.phase {
            Phase::Failed(reason) => Some(reason),
            _ => None,
        }
    }

    /// The result, once there is one.
    pub fn finished(&self) -> Option<&Finished> {
        match &self.phase {
            Phase::Finished(finished) => Some(finished),
            _ => None,
        }
    }

    /// Changes when there is another list of duplicates, and not with what
    /// the user decides about it.
    pub fn results(&self) -> usize {
        self.results
    }

    /// Whether the user decided anything that a new search would lose.
    pub fn has_decisions(&self) -> bool {
        let by_user = |state: &State| matches!(state, State::Keep { by: By::User, .. });
        !self.locked
            && self.finished().is_some_and(|f| {
                f.comparison.has_folder_choices() || f.comparison.duplicates().iter().any(|one| by_user(one.state()))
            })
    }

    /// Ends deciding, once files are being changed. The result shows what was
    /// there before then.
    pub fn lock(&mut self, cx: &mut Context<Self>) {
        self.locked = true;
        self.stop_confirming(cx);
        cx.notify();
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Decides which copies of a duplicate stay. All others go.
    pub fn keep(&mut self, duplicate: usize, copies: &[FileId], cx: &mut Context<Self>) {
        // It is only refused where the page offers nothing to press.
        if self.decidable().is_some_and(|comparison| comparison.decide(duplicate, copies)) {
            cx.notify();
        }
    }

    /// Lets the rules decide about a duplicate again.
    pub fn reset(&mut self, duplicate: usize, cx: &mut Context<Self>) {
        if let Some(comparison) = self.decidable() {
            comparison.reset(duplicate);
            cx.notify();
        }
    }

    /// Marks missing files to be copied or moved to this folder on the other
    /// side, or takes that back, see [`Comparison::transfer`].
    pub fn transfer(&mut self, files: &[FileId], folder: Option<&str>, kind: Option<Kind>, cx: &mut Context<Self>) {
        if let Some(comparison) = self.decidable() {
            comparison.transfer(files, folder, kind);
            cx.notify();
        }
    }

    /// Says that two folders belong together, see [`Comparison::assign`].
    pub fn assign(&mut self, side: Side, path: &str, other: &str, cx: &mut Context<Self>) {
        // It is only refused where the page offers nothing to press.
        if self.decidable().is_some_and(|comparison| comparison.assign(side, path, other)) {
            self.pairings += 1;
            cx.notify();
        }
    }

    /// Changes when folders belong together in another way.
    pub fn pairings(&self) -> usize {
        self.results + self.pairings
    }

    /// Judges the two copies that are shown now.
    pub fn judge(&mut self, judging: &mut Judging, choice: Choice, cx: &mut Context<Self>) {
        // It is only refused if there is nothing to judge.
        if self.decidable().is_some_and(|comparison| judging.judge(choice, comparison)) {
            cx.notify();
        }
    }

    /// Takes back the last of these choices.
    pub fn unjudge(&mut self, judging: &mut Judging, cx: &mut Context<Self>) {
        if self.decidable().is_some_and(|comparison| judging.go_back(comparison)) {
            cx.notify();
        }
    }

    fn decidable(&mut self) -> Option<&mut Comparison> {
        match &mut self.phase {
            Phase::Finished(finished) if !self.locked => Some(&mut finished.comparison),
            _ => None,
        }
    }

    /// Compares what seems to be the same byte by byte, which downloads it.
    /// The user agreed to that.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.locked || self.work.is_some() {
            return;
        }
        let Phase::Finished(finished) = &self.phase else { return };
        let (search, files) = (finished.search.clone(), finished.comparison.unconfirmed());
        self.progress.compared = None;
        let shared = Shared(Arc::new(Mutex::new(self.progress)));
        let progress = shared.clone();
        let read = background::run(async move {
            Ok(search.read(files, &|now| progress.update(|progress| progress.add(now))).await)
        });
        let work = cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                this.work = None;
                match (result, &mut this.phase) {
                    (Ok(confirmation), Phase::Finished(finished)) => {
                        finished.comparison.confirm(confirmation);
                        this.results += 1;
                    }
                    (Ok(_), _) => {}
                    // The files stay unconfirmed, and the user can try again.
                    (Err(error), _) => {
                        toast::error(t_args(cx, "found-download-failed", &[("details", &error.to_string())]), cx);
                    }
                }
                cx.notify();
            })
            .ok(); // nobody waits for it any more
        });
        self.work = Some(follow(shared, work, cx));
        cx.notify();
    }

    pub fn is_confirming(&self) -> bool {
        self.work.is_some() && self.finished().is_some()
    }

    /// Calls [`Self::confirm`] off. Nothing was changed yet.
    pub fn stop_confirming(&mut self, cx: &mut Context<Self>) {
        if self.is_confirming() {
            self.work = None;
            cx.notify();
        }
    }

    fn finish(&mut self, result: std::result::Result<Finished, Failure>, cx: &mut Context<Self>) {
        self.work = None;
        self.phase = match result {
            Ok(finished) => {
                self.results += 1;
                Phase::Finished(Box::new(finished))
            }
            Err(failure) => {
                let (key, error) = match &failure {
                    Failure::Synced(error) => ("search-synced-unknown", error),
                    Failure::Open(error) => ("search-failed", error),
                };
                tracing::warn!(%error, "a search could not start");
                Phase::Failed(t_args(cx, key, &[("details", &accounts::describe(error, cx))]))
            }
        };
        cx.notify();
    }
}

/// Shows how far the work is for as long as it runs. Dropping the result
/// calls off both.
fn follow(shared: Shared, work: Task<()>, cx: &mut Context<SearchRun>) -> Task<()> {
    let ticks = cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(TICK).await;
            let progress = shared.get();
            let shown = this.update(cx, |this, cx| {
                if this.work.is_some() && this.progress != progress {
                    this.progress = progress;
                    cx.notify();
                }
            });
            if shown.is_err() {
                return;
            }
        }
    });
    cx.spawn(async move |_, _| {
        let _ticks = ticks;
        work.await;
    })
}

/// Why a search could not start.
enum Failure {
    /// It is not known what is synchronized with OneDrive.
    Synced(Error),
    Open(Error),
}

async fn search(
    scope: Scope,
    rules: RuleSet,
    onedrive: Option<Arc<OneDrive>>,
    accounts: Vec<Account>,
    progress: Shared,
) -> std::result::Result<Finished, Failure> {
    let synced = synced(&scope, accounts).await.map_err(Failure::Synced)?;
    background::run(async move {
        let open = |place| open(place, &rules, onedrive.clone());
        let search = compare::Search::new(&scope, rules.clone(), &synced, open);
        let search = Arc::new(in_time(search).await?);
        progress.update(|progress| progress.synced = search.is_synced());
        let comparison = search.run(&|now| progress.update(|progress| progress.add(now))).await;
        Ok(Finished { search, comparison })
    })
    .await
    .map_err(Failure::Open)
}

/// Opens the places of a run that ended early, to go on with it. It asks what
/// is synchronized again, because that can have changed.
pub fn reopen(log: &Logged, cx: &App) -> impl Future<Output = Result<Run>> + Send + use<> {
    let (path, head) = (log.path.clone(), log.head.clone());
    let (onedrive, accounts) = (accounts::onedrive(cx), accounts::list(cx));
    async move {
        let synced = synced(&head.scope, accounts).await?;
        in_time(Run::resume(path, &synced, |place| open(place, &head.rules, onedrive.clone()))).await
    }
}

/// The folders that are synchronized with OneDrive, where that matters:
/// between a folder on this computer and one online.
async fn synced(scope: &Scope, accounts: Vec<Account>) -> Result<Vec<SyncedFolder>> {
    match scope {
        Scope::Two { source, target } if source.is_online() != target.is_online() => {}
        _ => return Ok(Vec::new()),
    }
    background::run(in_time(async move {
        // It asks the disk.
        tokio::task::spawn_blocking(move || onedrive::synced_folders(&accounts))
            .await
            .unwrap_or_else(|error| Err(Error::Internal(error.to_string())))
    }))
    .await
}

async fn in_time<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    let timeout = || Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into());
    tokio::time::timeout(PATIENCE, work).await.unwrap_or_else(|_| timeout())
}

/// The way to the files of a place.
fn open(
    place: Place,
    rules: &RuleSet,
    onedrive: Option<Arc<OneDrive>>,
) -> impl Future<Output = Result<Arc<dyn Storage>>> + use<> {
    let (excluded, shared) = (rules.excluded.clone(), rules.shared_folders);
    async move {
        let storage: Arc<dyn Storage> = match place {
            Place::Local { folder } => Arc::new(LocalStorage::open(folder, &excluded).await?),
            Place::OneDrive { account, folder } => {
                // The setup offers no account without it.
                let onedrive = onedrive.ok_or(Error::SignedOut)?;
                Arc::new(onedrive.storage(&account, &folder, &excluded, shared))
            }
        };
        Ok(storage)
    }
}

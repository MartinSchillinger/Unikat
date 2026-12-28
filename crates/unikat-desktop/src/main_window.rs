//! The window: a sidebar on the left, and next to it a search with its
//! steps, the rule sets or the settings.

mod accounts;
mod dry_run;
mod duplicates;
mod file_list;
mod folder_search;
mod folders;
mod judge;
mod logs;
mod rules;
mod settings;
mod setup;
mod sidebar;
pub mod updates;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon, Sizable, WindowExt};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, IntoElement, ParentElement, Pixels, Render,
    Role, SharedString, Size, Styled, Subscription, TestSupportExt, Window, div, prelude::*, px,
};
use unikat_core::place::{Scope, Side};
use unikat_core::run::log::Logged;
use unikat_core::run::place_of;

use crate::a11y::Pressable;
use crate::accounts::Accounts;
use crate::commands::{CONTEXT, CloseWindow, NewSearch, OpenSettings, Quit};
use crate::deletion::{Deletion, Ended};
use crate::i18n::{t, t_args};
use crate::previews::Previews;
use crate::search_run::SearchRun;
use crate::{controls, format, rule_library, search_run, theme, title_bar, toast};

use dry_run::{DryRunPage, SearchAgain};
use duplicates::{DuplicatesPage, Wish};
use folders::{FoldersPage, ShowPlan};
use judge::{JudgePage, Leave};
use logs::{LogsPage, Resume};
use rules::RulesPage;
use setup::SetupPage;
pub use setup::{Search, Start};

/// The smallest the window can be made.
pub const MIN_SIZE: Size<Pixels> = Size { width: px(900.), height: px(600.) };

/// The steps of a search, in the order the user goes through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Setup,
    Duplicates,
    Folders,
    DryRun,
}

impl Step {
    pub const ALL: [Step; 4] = [Step::Setup, Step::Duplicates, Step::Folders, Step::DryRun];

    fn id(self) -> &'static str {
        match self {
            Step::Setup => "step-setup",
            Step::Duplicates => "step-duplicates",
            Step::Folders => "step-folders",
            Step::DryRun => "step-dry-run",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Step::Setup => IconName::Search,
            Step::Duplicates => IconName::Copy,
            Step::Folders => IconName::FolderTree,
            Step::DryRun => IconName::ListChecks,
        }
    }

    /// The translation key of what the step is for.
    fn purpose(self) -> &'static str {
        match self {
            Step::Setup => "step-setup-purpose",
            Step::Duplicates => "step-duplicates-purpose",
            Step::Folders => "step-folders-purpose",
            Step::DryRun => "step-dry-run-purpose",
        }
    }
}

/// What the window shows next to the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Search(Step),
    /// Judging copies one by one, with the whole window.
    Judge,
    Rules,
    Logs,
    Settings,
}

pub struct MainWindow {
    page: Page,
    setup: Entity<SetupPage>,
    rules: Entity<RulesPage>,
    /// The search the user started last, and the pages with its result.
    run: Option<Entity<SearchRun>>,
    duplicates: Option<Entity<DuplicatesPage>>,
    folders: Option<Entity<FoldersPage>>,
    previews: Option<Entity<Previews>>,
    /// Only there while it is open.
    judge: Option<Entity<JudgePage>>,
    dry_run: Entity<DryRunPage>,
    logs: Entity<LogsPage>,
    /// The run that changes files, whatever page is open.
    deletion: Entity<Deletion>,
    focus: FocusHandle,
    updates: gpui_kit::Entity<updates::Updates>,
    _updates: Subscription,
    _appearance: Subscription,
    _accounts: Subscription,
}

impl MainWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let deletion = cx.new(|_| Deletion::default());
        let updates = cx.new(|cx| updates::Updates::new(deletion.clone(), cx));
        let focus = cx.focus_handle();
        // The shortcuts work from the start, before anything is clicked.
        window.focus(&focus, cx);
        let setup = cx.new(|cx| SetupPage::new(window, cx));
        cx.subscribe_in(&setup, window, |this, _, Start(search), window, cx| {
            this.ask_to_search(search.clone(), window, cx);
        })
        .detach();
        let rules = cx.new(|cx| RulesPage::new(window, cx));
        let dry_run = cx.new(|cx| DryRunPage::new(deletion.clone(), window, cx));
        cx.subscribe_in(&dry_run, window, |this, _, _: &SearchAgain, window, cx| this.new_search(window, cx)).detach();
        let logs = cx.new(|cx| LogsPage::new(deletion.clone(), cx));
        cx.subscribe(&logs, |this, _, Resume(log), cx| this.resume(log, cx)).detach();
        // A button that was pressed can go with its page. The shortcuts have to
        // work without it.
        cx.on_focus_lost(window, |this, window, cx| {
            if !window.has_active_dialog(cx) {
                window.focus(&this.focus, cx);
            }
        })
        .detach();
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.may_close(window, cx)).unwrap_or(true)
        });
        Self {
            page: Page::Search(Step::Setup),
            setup,
            rules,
            run: None,
            duplicates: None,
            folders: None,
            previews: None,
            judge: None,
            dry_run,
            logs,
            deletion,
            focus,
            // The settings show them too.
            _updates: cx.observe(&updates, |_, _, cx| cx.notify()),
            updates,
            _appearance: theme::follow_system(window, cx),
            _accounts: cx.observe_global::<Accounts>(|_, cx| cx.notify()),
        }
    }

    pub fn updates(&self) -> &gpui_kit::Entity<updates::Updates> {
        &self.updates
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// The search the user started last. Another one takes its place, so it
    /// has to be asked for again when the window changes.
    pub fn run(&self) -> Option<&Entity<SearchRun>> {
        self.run.as_ref()
    }

    /// Starts a search. Asks first if that would lose what the user decided
    /// about the last one.
    fn ask_to_search(&mut self, search: Search, window: &mut Window, cx: &mut Context<Self>) {
        if self.refuse_search(cx) {
            return;
        }
        if !self.run.as_ref().is_some_and(|run| run.read(cx).has_decisions()) {
            return self.start_search(search, window, cx);
        }
        let this = cx.entity();
        let (title, text) = (t(cx, "search-replace-title"), t(cx, "search-replace-text"));
        controls::confirm(title, text, t(cx, "search-start"), window, cx, move |window, cx| {
            this.update(cx, |this, cx| this.start_search(search.clone(), window, cx));
        });
    }

    /// While files are changed, what a search finds would not be true any more.
    /// Tells the user so.
    fn refuse_search(&self, cx: &mut Context<Self>) -> bool {
        let busy = self.deletion.read(cx).is_busy();
        if busy {
            toast::error(t(cx, "run-busy"), cx);
        }
        busy
    }

    /// Every search starts here. It takes the place of the last one, which
    /// ends if it still runs.
    fn start_search(&mut self, search: Search, window: &mut Window, cx: &mut Context<Self>) {
        // It may have begun while the user was asked.
        if self.refuse_search(cx) {
            return;
        }
        let run = cx.new(|cx| SearchRun::start(search, cx));
        self.open_search(run, window, cx);
    }

    /// Shows a search instead of the last one. No files may be being changed.
    pub fn open_search(&mut self, run: Entity<SearchRun>, window: &mut Window, cx: &mut Context<Self>) {
        self.deletion.update(cx, |deletion, cx| deletion.clear(cx));
        self.dry_run.update(cx, |page, cx| page.set_search(run.clone(), cx));
        // The title and the sidebar show it, too.
        cx.observe(&run, |_, _, cx| cx.notify()).detach();
        let previews = cx.new(|cx| Previews::new(run.clone(), cx));
        let page = cx.new(|cx| DuplicatesPage::new(run.clone(), previews.clone(), window, cx));
        cx.subscribe_in(&page, window, |this, _, wish, window, cx| match wish {
            Wish::Cancel => {
                (this.run, this.duplicates, this.previews, this.folders) = (None, None, None, None);
                this.dry_run.update(cx, |page, cx| page.clear_search(cx));
                this.show(Page::Search(Step::Setup), cx);
            }
            Wish::Again => {
                if let Some(search) = this.run.as_ref().map(|run| run.read(cx).setup().clone()) {
                    this.ask_to_search(search, window, cx);
                }
            }
            Wish::Continue => this.show_dry_run(window, cx),
            Wish::Judge(duplicates) => this.open_judge(duplicates.clone(), window, cx),
        })
        .detach();
        let folders = cx.new(|cx| FoldersPage::new(run.clone(), cx));
        cx.subscribe_in(&folders, window, |this, _, _: &ShowPlan, window, cx| this.show_dry_run(window, cx)).detach();
        (self.run, self.duplicates) = (Some(run), Some(page));
        (self.previews, self.folders) = (Some(previews), Some(folders));
        self.show(Page::Search(Step::Duplicates), cx);
    }

    fn show_dry_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Search(Step::DryRun), cx);
        // Without a dry run, the question comes at once.
        let ask = self.run.as_ref().is_some_and(|run| !run.read(cx).setup().rules.dry_run);
        if ask && self.deletion.read(cx).run().is_none() {
            self.dry_run.update(cx, |page, cx| page.ask(window, cx));
        }
    }

    /// Judges these duplicates one by one.
    fn open_judge(&mut self, positions: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(run), Some(duplicates), Some(previews)) = (&self.run, &self.duplicates, &self.previews) else {
            return;
        };
        if positions.is_empty() || run.read(cx).finished().is_none() {
            return;
        }
        let title = duplicates.read(cx).open_folder_name(cx);
        let (run, duplicates, previews) = (run.clone(), duplicates.clone(), previews.clone());
        let page = cx.new(|cx| JudgePage::new(run, previews, duplicates, positions, title, cx));
        cx.subscribe_in(&page, window, |this, _, leave, window, cx| match leave {
            Leave::Back => this.show(Page::Search(Step::Duplicates), cx),
            Leave::DryRun => this.show_dry_run(window, cx),
            Leave::NextFolder => {
                if let Some(page) = this.duplicates.clone() {
                    page.update(cx, |page, cx| page.judge_next(cx));
                }
            }
        })
        .detach();
        self.judge = Some(page);
        self.show(Page::Judge, cx);
    }

    /// What the last search is called: the places it goes through.
    fn search_title(&self, cx: &App) -> Option<SharedString> {
        self.scope_title(&self.run.as_ref()?.read(cx).setup().scope, cx)
    }

    fn scope_title(&self, scope: &Scope, cx: &App) -> Option<SharedString> {
        let name = |side| place_of(scope, side).map(|place| format::short_place(place, cx));
        let source = name(Side::Source)?;
        Some(match name(Side::Target) {
            Some(target) => t_args(cx, "search-title", &[("source", &source), ("target", &target)]),
            None => source,
        })
    }

    pub fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        if matches!(page, Page::Rules | Page::Search(Step::Setup)) {
            // Another Unikat may have changed them.
            rule_library::reload(cx);
        }
        if page == Page::Logs {
            self.logs.update(cx, |logs, cx| logs.reload(cx));
        }
        if page != Page::Judge {
            self.judge = None;
        }
        theme::darken(page == Page::Judge, cx);
        self.page = page;
        cx.notify();
    }

    /// The run that changes files.
    pub fn deletion(&self) -> &Entity<Deletion> {
        &self.deletion
    }

    /// Whether the window can close now. If files are changed, the user is
    /// asked, and it closes once the run has ended properly.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.deletion.read(cx).is_busy() {
            return true;
        }
        let this = cx.entity();
        let (title, text) = (t(cx, "run-quit-title"), t(cx, "run-quit-text"));
        controls::confirm(title, text, t(cx, "run-quit-agree"), window, cx, move |window, cx| {
            this.update(cx, |this, cx| {
                if !this.deletion.read(cx).is_busy() {
                    window.remove_window(); // it ended while the question was open
                    return;
                }
                cx.subscribe_in(&this.deletion, window, |_, _, _: &Ended, window, _| window.remove_window()).detach();
                this.deletion.update(cx, |deletion, cx| deletion.stop(cx));
            });
        });
        false
    }

    /// Starts over with setting up a search.
    fn new_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Search(Step::Setup), cx);
        self.setup.update(cx, |setup, cx| setup.reset(window, cx));
    }

    /// Goes on with the run of a log, and shows it.
    fn resume(&mut self, log: &Logged, cx: &mut Context<Self>) {
        let prepare = search_run::reopen(log, cx);
        self.deletion.update(cx, |deletion, cx| deletion.resume(prepare, cx));
        self.show(Page::Search(Step::DryRun), cx);
    }

    fn render_search(&self, step: Step, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tabs = Step::ALL.map(|tab| {
            let active = tab == step;
            let label = t(cx, tab.id());
            div()
                .id(tab.id())
                .pressable(cx)
                .role(Role::Tab)
                .test_support()
                .aria_label(label.clone())
                .aria_selected(active)
                .px_1()
                .pt_3()
                .pb_2()
                .border_b_3()
                .cursor_pointer()
                .when(active, |el| {
                    el.border_color(theme.primary).text_color(theme.primary).font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |el| {
                    el.border_color(gpui_kit::transparent_black())
                        .text_color(theme.muted_foreground)
                        .hover(|el| el.text_color(theme.foreground))
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.show(Page::Search(tab), cx)))
        });
        let title = match step {
            Step::Setup => None,
            // It can be a run of an earlier search.
            Step::DryRun if let Some(run) = self.deletion.read(cx).run() => self.scope_title(&run.head().scope, cx),
            _ => self.search_title(cx),
        };
        let title = title.unwrap_or_else(|| t(cx, "search-new"));
        let redundant = self.run.as_ref().filter(|_| step == Step::Duplicates).and_then(|run| {
            let bytes = run.read(cx).finished()?.comparison.redundant().bytes;
            Some(duplicates::render_redundant(bytes, cx))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_8()
                    .pt_5()
                    .pb_2()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap_4()
                    .child(heading(title))
                    .children(redundant),
            )
            .child(
                div()
                    .id("steps")
                    .role(Role::TabList)
                    .test_support()
                    .aria_label(t(cx, "steps-label"))
                    .flex()
                    .gap_6()
                    .px_8()
                    .border_b_1()
                    .border_color(theme.border)
                    .children(tabs),
            )
            .child(match (step, &self.duplicates, &self.folders) {
                (Step::Setup, ..) => self.setup.clone().into_any_element(),
                (Step::DryRun, ..) => self.dry_run.clone().into_any_element(),
                (Step::Duplicates, Some(page), _) => page.clone().into_any_element(),
                (Step::Folders, _, Some(page)) => page.clone().into_any_element(),
                (Step::Duplicates | Step::Folders, ..) => {
                    let note = t(cx, "found-no-search");
                    empty(step.icon(), t(cx, step.id()), t(cx, step.purpose()), note, cx).into_any_element()
                }
            })
            .into_any_element()
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.page {
            Page::Judge => {
                self.judge.clone().map(IntoElement::into_any_element).unwrap_or_else(|| div().into_any_element())
            }
            Page::Search(step) => self.render_search(step, cx),
            Page::Rules => self.rules.clone().into_any_element(),
            Page::Logs => self.logs.clone().into_any_element(),
            Page::Settings => self.render_settings(cx),
        };
        let sidebar = (self.page != Page::Judge).then(|| self.render_sidebar(window, cx).into_any_element());
        let theme = cx.theme();
        div()
            .key_context(CONTEXT)
            // Here, so that the keys work whatever has the focus.
            .on_key_down(cx.listener(|this, event, _, cx| {
                if let Some(page) = this.judge.clone() {
                    page.update(cx, |page, cx| page.key_down(event, cx));
                }
            }))
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &NewSearch, window, cx| this.new_search(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.show(Page::Settings, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                if this.may_close(window, cx) {
                    window.remove_window();
                }
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                if this.may_close(window, cx) {
                    cx.quit();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .children(title_bar::render(window, cx))
            .child(self.updates.clone())
            .child(
                div().flex_1().min_h_0().flex().children(sidebar).child(
                    div()
                        .id("content")
                        .role(Role::Main)
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_y_scroll()
                        .child(content),
                ),
            )
    }
}

/// The title of a page.
fn heading(title: SharedString) -> impl IntoElement {
    div()
        .id("heading")
        .role(Role::Heading)
        .test_support()
        .aria_level(1)
        .aria_label(title.clone())
        .min_w_0()
        .truncate()
        .text_2xl()
        .font_weight(FontWeight::BOLD)
        .child(title)
}

/// Stands where there is nothing to show yet, and says what will be there.
fn empty(icon: IconName, title: SharedString, purpose: SharedString, note: SharedString, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .id("empty")
        .role(Role::Note)
        .test_support()
        .aria_label(format!("{title}. {purpose} {note}"))
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .p_8()
        .text_center()
        .child(Icon::new(icon).large().text_color(theme.muted_foreground))
        .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(div().max_w(px(460.)).child(purpose))
        .child(div().text_color(theme.muted_foreground).child(note))
}

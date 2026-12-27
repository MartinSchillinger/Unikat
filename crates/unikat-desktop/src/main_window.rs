//! The window: a sidebar on the left, and next to it a search with its
//! steps, the rule sets or the settings.

mod accounts;
mod duplicates;
mod rules;
mod settings;
mod setup;
mod sidebar;
pub mod updates;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon, Sizable};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, IntoElement, ParentElement, Pixels, Render,
    Role, SharedString, Size, Styled, Subscription, TestSupportExt, Window, div, prelude::*, px,
};
use unikat_core::place::Side;

use crate::a11y::Pressable;
use crate::accounts::Accounts;
use crate::commands::{CONTEXT, CloseWindow, NewSearch, OpenSettings};
use crate::i18n::{t, t_args};
use crate::search_run::SearchRun;
use crate::{controls, format, rule_library, theme, title_bar};

use duplicates::{DuplicatesPage, Wish};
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
    Rules,
    Settings,
}

pub struct MainWindow {
    page: Page,
    setup: Entity<SetupPage>,
    rules: Entity<RulesPage>,
    /// The search the user started last, and the page with its result.
    run: Option<Entity<SearchRun>>,
    duplicates: Option<Entity<DuplicatesPage>>,
    focus: FocusHandle,
    updates: gpui_kit::Entity<updates::Updates>,
    _updates: Subscription,
    _appearance: Subscription,
    _accounts: Subscription,
}

impl MainWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let updates = cx.new(updates::Updates::new);
        let focus = cx.focus_handle();
        // The shortcuts work from the start, before anything is clicked.
        window.focus(&focus, cx);
        let setup = cx.new(|cx| SetupPage::new(window, cx));
        cx.subscribe_in(&setup, window, |this, _, Start(search), window, cx| {
            this.ask_to_search(search.clone(), window, cx);
        })
        .detach();
        let rules = cx.new(|cx| RulesPage::new(window, cx));
        Self {
            page: Page::Search(Step::Setup),
            setup,
            rules,
            run: None,
            duplicates: None,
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
        if !self.run.as_ref().is_some_and(|run| run.read(cx).has_decisions()) {
            return self.start_search(search, window, cx);
        }
        let this = cx.entity();
        let (title, text) = (t(cx, "search-replace-title"), t(cx, "search-replace-text"));
        controls::confirm(title, text, t(cx, "search-start"), window, cx, move |window, cx| {
            this.update(cx, |this, cx| this.start_search(search.clone(), window, cx));
        });
    }

    /// Every search starts here. It takes the place of the last one, which
    /// ends if it still runs.
    fn start_search(&mut self, search: Search, window: &mut Window, cx: &mut Context<Self>) {
        let run = cx.new(|cx| SearchRun::start(search, cx));
        // The title and the sidebar show it, too.
        cx.observe(&run, |_, _, cx| cx.notify()).detach();
        let page = cx.new(|cx| DuplicatesPage::new(run.clone(), window, cx));
        cx.subscribe_in(&page, window, |this, _, wish, window, cx| match wish {
            Wish::Cancel => {
                (this.run, this.duplicates) = (None, None);
                this.show(Page::Search(Step::Setup), cx);
            }
            Wish::Again => {
                if let Some(search) = this.run.as_ref().map(|run| run.read(cx).setup().clone()) {
                    this.ask_to_search(search, window, cx);
                }
            }
            Wish::Continue => this.show(Page::Search(Step::DryRun), cx),
        })
        .detach();
        (self.run, self.duplicates) = (Some(run), Some(page));
        self.show(Page::Search(Step::Duplicates), cx);
    }

    /// What the last search is called: the places it goes through.
    fn search_title(&self, cx: &App) -> Option<SharedString> {
        let run = self.run.as_ref()?.read(cx);
        let name = |side| run.place(side).map(|place| format::short_place(place, cx));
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
        self.page = page;
        cx.notify();
    }

    /// Starts over with setting up a search.
    fn new_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Search(Step::Setup), cx);
        self.setup.update(cx, |setup, cx| setup.reset(window, cx));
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
            .child(match step {
                Step::Setup => self.setup.clone().into_any_element(),
                Step::Duplicates => match &self.duplicates {
                    Some(page) => page.clone().into_any_element(),
                    None => {
                        let note = t(cx, "found-no-search");
                        empty(step.icon(), t(cx, step.id()), t(cx, step.purpose()), note, cx).into_any_element()
                    }
                },
                _ => coming(step.icon(), t(cx, step.id()), t(cx, step.purpose()), cx).into_any_element(),
            })
            .into_any_element()
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.page {
            Page::Search(step) => self.render_search(step, cx),
            Page::Rules => self.rules.clone().into_any_element(),
            Page::Settings => self.render_settings(cx),
        };
        let theme = cx.theme();
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &NewSearch, window, cx| this.new_search(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.show(Page::Settings, cx)))
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .children(title_bar::render(window, cx))
            .child(self.updates.clone())
            .child(
                div().flex_1().min_h_0().flex().child(self.render_sidebar(window, cx)).child(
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

/// Stands where a part of Unikat is not built yet, and says what it will do.
fn coming(icon: IconName, title: SharedString, purpose: SharedString, cx: &App) -> impl IntoElement {
    empty(icon, title, purpose, t(cx, "not-built-yet"), cx)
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

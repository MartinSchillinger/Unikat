//! Setting up a search: where it looks, and by which rules.

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::future::{Either, join_all, select};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::{AppContext, Entity, EventEmitter, Focusable, PathPromptOptions, Task};
use unikat_core::place::{AccountId, Place, Scope, Side};
use unikat_core::rule_sets::typed_folder;
use unikat_core::rules::RuleSet;
use unikat_core::{Error, names};

use super::rules::{confirm_discard, render_notices};
use super::*;
use crate::accounts::{self, Accounts};
use crate::controls::{Choice, dropdown, field, problem};
use crate::i18n;
use crate::rule_editor::{RuleEditor, Shows};
use crate::{background, folder_picker, rule_library, theme::side_colors, toast};

/// How long a disk may take to answer. A network drive that is gone can
/// otherwise block for minutes.
const PATIENCE: Duration = Duration::from_secs(15);

/// A search the user set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    pub scope: Scope,
    pub rules: RuleSet,
}

/// The user wants to search.
pub struct Start(pub Search);

/// Where a place can be.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Location {
    Computer,
    OneDrive(AccountId),
}

/// Every location the user can choose.
fn locations(cx: &App) -> Vec<(Location, SharedString)> {
    let onedrive = accounts::list(cx).into_iter().map(|account| {
        // Two accounts can be of the same kind.
        let label = format!("{} · {}", accounts::name(&account, cx), account.email);
        (Location::OneDrive(account.id), label.into())
    });
    onedrive.chain([(Location::Computer, t(cx, "place-computer"))]).collect()
}

/// A folder that is there, to tell whether two overlap.
enum Real {
    /// Without links on the way.
    Computer(PathBuf),
    OneDrive(AccountId, String),
}

impl Real {
    fn overlaps(&self, other: &Self) -> bool {
        match (self, other) {
            (Real::Computer(a), Real::Computer(b)) => a.starts_with(b) || b.starts_with(a),
            (Real::OneDrive(a, one), Real::OneDrive(b, two)) => {
                let (one, two) = (names::key(one), names::key(two));
                a == b && (names::is_within(&one, &two) || names::is_within(&two, &one))
            }
            _ => false,
        }
    }
}

/// One of the places, as far as it is filled in.
struct PlaceForm {
    location: Location,
    /// The folder on this computer and the one in OneDrive. Each stays when
    /// the user changes to the other location and back.
    on_computer: Entity<InputState>,
    in_onedrive: Entity<InputState>,
    /// What is wrong with it.
    problem: Option<SharedString>,
}

impl PlaceForm {
    fn new(window: &mut Window, cx: &mut Context<SetupPage>) -> Self {
        let mut field = |placeholder| {
            let folder = cx.new(|cx| i18n::input(placeholder, window, cx));
            cx.subscribe(&folder, |this: &mut SetupPage, folder, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.folder_changed(&folder, cx);
                }
            })
            .detach();
            folder
        };
        let (on_computer, in_onedrive) = (field("place-folder-placeholder"), field("place-whole-onedrive"));
        Self { location: Location::Computer, on_computer, in_onedrive, problem: None }
    }

    /// The field for the folder at the chosen location.
    fn folder(&self) -> &Entity<InputState> {
        match self.location {
            Location::Computer => &self.on_computer,
            Location::OneDrive(_) => &self.in_onedrive,
        }
    }

    /// The place, or the key of what is missing.
    fn place(&self, cx: &App) -> Result<Place, &'static str> {
        let typed = self.folder().read(cx).value();
        match &self.location {
            Location::Computer => match PathBuf::from(typed.trim()) {
                folder if folder.as_os_str().is_empty() => Err("place-missing"),
                folder if !folder.is_absolute() => Err("place-not-absolute"),
                folder => Ok(Place::Local { folder }),
            },
            Location::OneDrive(account) => {
                // `/Bilder` is as clear as `Bilder` here, and `/` is the top.
                let below = typed.trim().trim_start_matches('/');
                let folder = if below.is_empty() { Some(String::new()) } else { typed_folder(below) };
                let folder = folder.ok_or("place-not-in-onedrive")?;
                Ok(Place::OneDrive { account: account.clone(), folder })
            }
        }
    }
}

pub struct SetupPage {
    /// Whether two places are compared, and not one searched.
    two: bool,
    /// The source or single folder, then the target.
    places: [PlaceForm; 2],
    /// The two places cannot be compared with each other.
    overlap: bool,
    editor: Entity<RuleEditor>,
    /// The field for the name while the rules are saved under a new one.
    new_name: Option<Entity<InputState>>,
    /// Looks at the folders before the search starts. Dropping it stops that.
    checking: Option<Task<()>>,
}

impl EventEmitter<Start> for SetupPage {}

impl SetupPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| RuleEditor::new(Shows::TwoPlaces, window, cx));
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Accounts>(Self::accounts_changed).detach();
        let places = [PlaceForm::new(window, cx), PlaceForm::new(window, cx)];
        Self { two: true, places, overlap: false, editor, new_name: None, checking: None }
    }

    /// Starts over with empty places and new rules. Asks first if that would
    /// lose changes to a rule set.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        let reset = move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.set_two(true, cx);
                this.new_name = None;
                for place in &this.places {
                    for folder in [&place.on_computer, &place.in_onedrive] {
                        folder.update(cx, |folder, cx| folder.set_value("", window, cx));
                    }
                }
                for place in &mut this.places {
                    (place.location, place.problem) = (Location::Computer, None);
                }
                this.editor.update(cx, |editor, cx| editor.load(None, window, cx));
                this.places_changed(cx);
            });
        };
        if self.editor.read(cx).is_changed(cx) {
            confirm_discard(window, cx, reset);
        } else {
            window.defer(cx, reset);
        }
    }

    fn set_two(&mut self, two: bool, cx: &mut Context<Self>) {
        self.two = two;
        let shows = if two { Shows::TwoPlaces } else { Shows::OneFolder };
        self.editor.update(cx, |editor, cx| editor.set_shows(shows, cx));
        self.places_changed(cx);
    }

    fn in_use(&self) -> &[PlaceForm] {
        if self.two { &self.places } else { &self.places[..1] }
    }

    fn places_changed(&mut self, cx: &mut Context<Self>) {
        self.checking = None;
        self.overlap = false;
        let tops = self.in_use().iter().filter_map(|place| match place.place(cx) {
            Ok(Place::Local { folder }) => Some(folder),
            _ => None,
        });
        let tops = tops.collect();
        self.editor.update(cx, |editor, cx| editor.set_tops(tops, cx));
        cx.notify();
    }

    fn folder_changed(&mut self, folder: &Entity<InputState>, cx: &mut Context<Self>) {
        if let Some(place) = self.places.iter_mut().find(|place| place.folder() == folder) {
            place.problem = None;
        }
        self.places_changed(cx);
    }

    /// An account that is chosen can be removed in the settings.
    fn accounts_changed(&mut self, cx: &mut Context<Self>) {
        let known = locations(cx);
        let gone = |place: &&mut PlaceForm| !known.iter().any(|(location, _)| *location == place.location);
        let mut any = false;
        for place in self.places.iter_mut().filter(gone) {
            (place.location, place.problem) = (Location::Computer, Some(t(cx, "place-account-gone")));
            any = true;
        }
        if any {
            self.places_changed(cx);
        }
        cx.notify(); // an account can be new
    }

    fn swap(&mut self, cx: &mut Context<Self>) {
        self.places.swap(0, 1);
        self.places_changed(cx);
    }

    fn pick_folder(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The field, not its number: the places can be swapped meanwhile.
        let folder = self.places[index].folder().clone();
        if let Location::OneDrive(account) = &self.places[index].location {
            let start = match self.places[index].place(cx) {
                Ok(Place::OneDrive { folder, .. }) => folder,
                _ => String::new(),
            };
            let this = cx.entity();
            folder_picker::open(account.clone(), start, window, cx, move |path, window, cx| {
                folder.update(cx, |folder, cx| folder.set_value(path, window, cx));
                this.update(cx, |this, cx| this.folder_changed(&folder, cx));
            });
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t(cx, "folder-pick")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = toast::chosen(paths, cx).await.and_then(|paths| paths.into_iter().next()) else { return };
            this.update_in(cx, |this, window, cx| match path.to_str() {
                Some(path) => {
                    folder.update(cx, |folder, cx| folder.set_value(path.to_owned(), window, cx));
                    this.folder_changed(&folder, cx); // a field only tells what is typed
                }
                None => toast::error(t(cx, "folder-name-unreadable"), cx),
            })
            .ok(); // the window is closed
        })
        .detach();
    }

    /// Opens a saved rule set, or a new one. Asks first if that would lose
    /// changes.
    fn choose_rules(&mut self, rules: Option<RuleSet>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        let choose = move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.new_name = None;
                this.editor.update(cx, |editor, cx| editor.load(rules.clone(), window, cx));
                cx.notify();
            });
        };
        if self.editor.read(cx).is_changed(cx) {
            confirm_discard(window, cx, choose);
        } else {
            window.defer(cx, choose);
        }
    }

    fn ask_for_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| i18n::input("rules-name-placeholder", window, cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_as(window, cx);
            }
        })
        .detach();
        self.new_name = Some(input);
        cx.notify();
    }

    fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.new_name else { return };
        let name = input.read(cx).value().to_string();
        if self.editor.update(cx, |editor, cx| editor.save_as(name, window, cx)) {
            self.new_name = None;
        }
        cx.notify();
    }

    /// Looks whether the search can start, and starts it.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking.is_some() {
            return;
        }
        let mut places = Vec::new();
        let count = self.in_use().len();
        for place in &mut self.places[..count] {
            match place.place(cx) {
                Ok(found) => {
                    place.problem = None;
                    places.push(found);
                }
                Err(key) => place.problem = Some(t(cx, key)),
            }
        }
        let rules = self.editor.update(cx, |editor, cx| editor.complete(window, cx));
        cx.notify();
        if rules.is_none() || places.len() < count {
            return;
        }
        let looks = places.iter().map(|place| look_at(place, cx)).collect::<Vec<_>>();
        self.checking = Some(cx.spawn_in(window, async move |this, cx| {
            let looked = join_all(looks).await;
            this.update_in(cx, |this, window, cx| this.looked(places, looked, window, cx)).ok(); // the window is closed
        }));
    }

    /// Starts the search if every place is there and they are not the same.
    fn looked(
        &mut self,
        places: Vec<Place>,
        looked: Vec<Result<Real, SharedString>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.checking = None;
        cx.notify();
        for (place, looked) in self.places.iter_mut().zip(&looked) {
            place.problem = looked.as_ref().err().cloned();
        }
        let Ok(real) = looked.into_iter().collect::<Result<Vec<_>, _>>() else { return };
        self.overlap = matches!(&real[..], [source, target] if source.overlaps(target));
        if self.overlap {
            return;
        }
        // Read only now, since the rules can be changed meanwhile.
        let Some(rules) = self.editor.update(cx, |editor, cx| editor.complete(window, cx)) else { return };
        if rules.shared_folders && self.refuse_shared(cx) {
            return;
        }
        let mut places = places.into_iter();
        let scope = match (places.next(), places.next()) {
            (Some(source), Some(target)) => Scope::Two { source, target },
            (Some(folder), None) => Scope::One(folder),
            (None, _) => return,
        };
        cx.emit(Start(Search { scope, rules }));
    }

    /// Says at which places shared folders cannot be searched although the
    /// rules ask for it. Returns whether there are any.
    fn refuse_shared(&mut self, cx: &App) -> bool {
        let refused: Vec<_> = accounts::list(cx)
            .into_iter()
            .filter(|account| !account.shared_access)
            .map(|account| Location::OneDrive(account.id))
            .collect();
        let count = self.in_use().len();
        let mut any = false;
        for place in self.places[..count].iter_mut().filter(|place| refused.contains(&place.location)) {
            place.problem = Some(t(cx, "place-shared-not-allowed"));
            any = true;
        }
        any
    }

    fn render_place(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let place = &self.places[index];
        let side = Side::BOTH[index];
        let colors = side_colors(side, theme.mode);
        let (id, title) = match side {
            Side::Source if self.two => ("source", t(cx, "side-source")),
            Side::Source => ("source", t(cx, "side-folder")),
            Side::Target => ("target", t(cx, "side-target")),
        };
        let choices = locations(cx).into_iter().map(|(location, label)| {
            let this = cx.entity();
            Choice::new(label, place.location == location, move |_, cx| {
                this.update(cx, |this, cx| {
                    let place = &mut this.places[index];
                    (place.location, place.problem) = (location.clone(), None);
                    this.places_changed(cx);
                })
            })
        });
        let choices = choices.collect();
        let (location_id, folder_id, pick_id) = match side {
            Side::Source => ("source-location", "source-folder", "source-pick"),
            Side::Target => ("target-location", "target-folder", "target-pick"),
        };
        // Both sides have these controls, so their names say which it is.
        let name = |key: &str| SharedString::from(format!("{title}: {}", t(cx, key)));
        let (location_name, folder_name, pick_name) =
            (name("place-location"), name("place-folder"), name("folder-pick"));
        let hint = match place.location {
            Location::Computer => t(cx, "place-computer-info"),
            Location::OneDrive(_) => t(cx, "place-onedrive-info"),
        };
        div()
            .id(id)
            .role(Role::Group)
            .test_support()
            .aria_label(title.clone())
            .flex_1()
            .min_w(px(280.))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(colors.background)
            .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(colors.text).child(title))
            .child(field(t(cx, "place-location"), dropdown(location_id, location_name, choices)))
            .child(field(
                t(cx, "place-folder"),
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(place.folder()).id(folder_id).aria_label(folder_name)),
                    )
                    .child(
                        Button::new(pick_id)
                            .outline()
                            .icon(IconName::Folder)
                            .label(t(cx, "folder-pick"))
                            .accessibility_label(pick_name)
                            .on_click(cx.listener(move |this, _, window, cx| this.pick_folder(index, window, cx))),
                    ),
            ))
            .child(match &place.problem {
                Some(text) => problem(format!("{id}-problem"), text.clone(), cx),
                None => div().text_xs().child(hint).into_any_element(),
            })
    }

    /// Two places or one folder.
    fn render_kind(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let kinds = [("kind-two", true), ("kind-one", false)].map(|(key, two)| {
            let chosen = self.two == two;
            let label = t(cx, key);
            div()
                .id(key)
                .pressable(cx)
                .role(Role::RadioButton)
                .test_support()
                .aria_label(label.clone())
                .aria_selected(chosen)
                .px_4()
                .py_1p5()
                .rounded(theme.radius)
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .when(chosen, |el| el.bg(theme.background).shadow_sm())
                .when(!chosen, |el| el.text_color(theme.muted_foreground))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.set_two(two, cx)))
        });
        div()
            .id("kind")
            .role(Role::RadioGroup)
            .test_support()
            .aria_label(t(cx, "kind-title"))
            .self_start()
            .flex()
            .gap_1()
            .p_1()
            .rounded(theme.radius_lg)
            .bg(theme.secondary)
            .children(kinds)
    }

    fn render_rules(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let editor = self.editor.read(cx);
        let (seen, changed) = (editor.seen().cloned(), editor.is_changed(cx));
        let error = editor.error().cloned();
        let choice = |label, rules: Option<RuleSet>| {
            let this = cx.entity();
            let current = seen.as_ref().map(|rules| &rules.name) == rules.as_ref().map(|rules| &rules.name);
            Choice::new(label, current, move |window, cx| {
                this.update(cx, |this, cx| this.choose_rules(rules.clone(), window, cx))
            })
        };
        let mut choices: Vec<_> =
            rule_library::list(cx).iter().map(|rules| choice(rules.name.clone().into(), Some(rules.clone()))).collect();
        choices.push(choice(t(cx, "rules-new"), None));
        let save = (seen.is_some() && changed).then(|| {
            Button::new("setup-save").outline().label(t(cx, "rules-save")).on_click(cx.listener(
                |this, _, window, cx| {
                    this.editor.update(cx, |editor, cx| editor.save(window, cx));
                },
            ))
        });
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(t(cx, "rules-one")));
        let head = match &self.new_name {
            None => head
                .child(div().w(px(260.)).child(dropdown("setup-rules", t(cx, "rules-one"), choices)))
                .children(save)
                .child(
                    Button::new("setup-save-as")
                        .outline()
                        .label(t(cx, "rules-save-as"))
                        .on_click(cx.listener(|this, _, window, cx| this.ask_for_name(window, cx))),
                )
                .when(changed, |el| {
                    el.child(div().text_xs().text_color(theme.muted_foreground).child(t(cx, "rules-unsaved")))
                }),
            Some(name) => head
                .child(div().w(px(260.)).child(Input::new(name).id("setup-name").aria_label(t(cx, "rules-name"))))
                .child(
                    Button::new("setup-name-save")
                        .primary()
                        .label(t(cx, "rules-save"))
                        .on_click(cx.listener(|this, _, window, cx| this.save_as(window, cx))),
                )
                .child(Button::new("setup-name-cancel").ghost().label(t(cx, "cancel")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.new_name = None;
                        cx.notify();
                    },
                ))),
        };
        div()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_4()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(head)
                    .children(error.map(|error| problem("setup-error", error, cx)))
                    .children(render_notices(cx)),
            )
            .child(div().p_4().child(self.editor.clone()))
    }
}

/// Looks whether a place can be searched, and says what is wrong if not.
fn look_at(place: &Place, cx: &App) -> Task<Result<Real, SharedString>> {
    match place.clone() {
        Place::Local { folder } => {
            let look = cx.background_spawn(async move { open(&folder) });
            let timeout = cx.background_executor().timer(PATIENCE);
            cx.spawn(async move |cx| {
                let looked = match select(look, timeout).await {
                    Either::Left((looked, _)) => looked,
                    Either::Right(_) => Err("place-no-answer"),
                };
                looked.map(Real::Computer).map_err(|key| cx.update(|cx| t(cx, key)))
            })
        }
        Place::OneDrive { account, folder } => {
            let Some(onedrive) = accounts::onedrive(cx) else {
                return Task::ready(Err(t(cx, "accounts-unavailable")));
            };
            // This has its own limits for how long OneDrive may take.
            let look = background::run(async move {
                let real = onedrive.is_folder(&account, &folder).await?;
                Ok(real.then_some(Real::OneDrive(account, folder)))
            });
            cx.spawn(async move |cx| {
                let error = match look.await {
                    Ok(Some(real)) => return Ok(real),
                    Ok(None) => return Err(cx.update(|cx| t(cx, "place-not-own-folder"))),
                    Err(error) => error,
                };
                tracing::info!(%error, "a place in OneDrive cannot be searched");
                Err(cx.update(|cx| match &error {
                    Error::Gone(_) => t(cx, "place-gone"),
                    Error::SignedOut => t(cx, "place-signed-out"),
                    error => accounts::describe(error, cx),
                }))
            })
        }
    }
}

/// The real path of a folder on this computer, or the key of why it cannot be
/// searched. Can block.
fn open(path: &Path) -> Result<PathBuf, &'static str> {
    match std::fs::read_dir(path) {
        // Some drives have no real path to tell; then the given one has to do.
        Ok(_) => Ok(path.canonicalize().unwrap_or_else(|_| path.to_owned())),
        Err(error) => {
            tracing::info!(%error, "a folder cannot be searched");
            Err(match error.kind() {
                std::io::ErrorKind::NotFound => "place-gone",
                std::io::ErrorKind::NotADirectory => "place-no-folder",
                std::io::ErrorKind::PermissionDenied => "place-forbidden",
                _ => "place-unreadable",
            })
        }
    }
}

impl Render for SetupPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let swap = t(cx, "places-swap");
        let checking = self.checking.is_some();
        let places =
            div().flex().flex_wrap().items_center().gap_3().child(self.render_place(0, cx)).when(self.two, |el| {
                el.child(
                    Button::new("places-swap")
                        .outline()
                        .icon(IconName::ArrowLeftRight)
                        .accessibility_label(swap.clone())
                        .tooltip(swap)
                        .on_click(cx.listener(|this, _, _, cx| this.swap(cx))),
                )
                .child(self.render_place(1, cx))
            });
        div()
            .px_8()
            .py_5()
            .flex()
            .flex_col()
            .gap_5()
            .child(self.render_kind(cx))
            .child(places)
            .when(self.overlap, |el| el.child(problem("places-overlap", t(cx, "places-overlap"), cx)))
            .child(self.render_rules(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(div().text_color(cx.theme().muted_foreground).child(t(cx, "search-changes-nothing")))
                    .child(
                        Button::new("search-start")
                            .primary()
                            .large()
                            .icon(IconName::Search)
                            .label(t(cx, "search-start"))
                            .loading(checking)
                            .disabled(checking)
                            .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
                    ),
            )
    }
}

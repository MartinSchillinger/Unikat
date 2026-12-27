//! The form for a rule set. Setting up a search and the page with the rule
//! sets both show it.
//!
//! What the user changes is a draft until they save it. A search can use the
//! draft as it is.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, PathPromptOptions, Render,
    Role, SharedString, Styled, TestSupportExt, Window, div, prelude::*, px,
};
use unikat_core::rule_sets::{picked_folder, typed_folder};
use unikat_core::rules::{DeleteIn, FileKinds, Keep, OneDriveCheck, RuleSet};

use crate::controls::{Choice, dropdown, field, option, problem, question};
use crate::i18n::{self, t, t_args};
use crate::rule_library::{self, RuleLibrary};
use crate::toast;

/// Which rules about deleting the form shows. The others do not matter for
/// the search that is being set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// Both, since a saved rule set works for both kinds of search.
    All,
    TwoPlaces,
    OneFolder,
}

/// The two fields that take a folder below the searched one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderField {
    Excluded,
    Preferred,
}

pub struct RuleEditor {
    draft: RuleSet,
    /// The saved rule set the draft started from.
    seen: Option<RuleSet>,
    shows: Shows,
    name: Entity<InputState>,
    excluded: Entity<InputState>,
    preferred: Entity<InputState>,
    /// The field whose folder is missing or not below the searched one.
    wrong_folder: Option<FolderField>,
    /// Why saving or deleting failed.
    error: Option<SharedString>,
    /// The searched folders on this computer, to pick folders below them.
    tops: Vec<PathBuf>,
}

impl RuleEditor {
    pub fn new(shows: Shows, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| i18n::input("rules-name-placeholder", window, cx));
        let excluded = cx.new(|cx| i18n::input("folder-below-placeholder", window, cx));
        let preferred = cx.new(|cx| i18n::input("folder-below-placeholder", window, cx));
        cx.subscribe(&name, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.draft.name = input.read(cx).value().to_string();
                this.changed(cx);
            }
        })
        .detach();
        cx.subscribe_in(&excluded, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.typed_in(FolderField::Excluded, cx),
            InputEvent::PressEnter { .. } => {
                this.exclude_typed(window, cx);
            }
            _ => {}
        })
        .detach();
        cx.subscribe(&preferred, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && matches!(this.draft.keep, Keep::InFolder(_)) {
                this.draft.keep = Keep::InFolder(typed_folder(&input.read(cx).value()).unwrap_or_default());
                this.typed_in(FolderField::Preferred, cx);
            }
        })
        .detach();
        cx.observe_global_in::<RuleLibrary>(window, Self::follow_library).detach();
        Self {
            draft: RuleSet::new(""),
            seen: None,
            shows,
            name,
            excluded,
            preferred,
            wrong_folder: None,
            error: None,
            tops: Vec::new(),
        }
    }

    pub fn draft(&self) -> &RuleSet {
        &self.draft
    }

    /// The saved rule set the draft started from.
    pub fn seen(&self) -> Option<&RuleSet> {
        self.seen.as_ref()
    }

    pub fn name_field(&self) -> &Entity<InputState> {
        &self.name
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Whether the draft differs from what it started from.
    pub fn is_changed(&self, cx: &App) -> bool {
        let typed = !self.excluded.read(cx).value().trim().is_empty();
        typed || self.seen.as_ref().map_or_else(|| self.draft != RuleSet::new(""), |seen| self.draft != *seen)
    }

    /// Starts over with a saved rule set, or with a new one.
    pub fn load(&mut self, rules: Option<RuleSet>, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = rules.clone().unwrap_or_else(|| RuleSet::new(""));
        self.seen = rules;
        self.wrong_folder = None;
        self.error = None;
        let preferred = match &self.draft.keep {
            Keep::InFolder(folder) => folder.clone(),
            _ => String::new(),
        };
        let name = self.draft.name.clone();
        for (input, text) in [(&self.name, name), (&self.excluded, String::new()), (&self.preferred, preferred)] {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        cx.notify();
    }

    pub fn set_shows(&mut self, shows: Shows, cx: &mut Context<Self>) {
        self.shows = shows;
        cx.notify();
    }

    pub fn set_tops(&mut self, tops: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.tops = tops;
        cx.notify();
    }

    /// The rules for a search, or `None` if something is missing, which the
    /// form then shows.
    pub fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<RuleSet> {
        if !self.exclude_typed(window, cx) {
            return None;
        }
        if self.shows != Shows::TwoPlaces && self.draft.keep == Keep::InFolder(String::new()) {
            self.wrong_folder = Some(FolderField::Preferred);
            cx.notify();
            return None;
        }
        Some(self.draft.clone())
    }

    /// Saves the draft under its name, over the rule set it started from.
    /// Returns whether that worked; if not, the form says why.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.save_over(self.seen.clone(), self.draft.name.clone(), window, cx)
    }

    /// Saves the draft as another rule set and leaves the one it started
    /// from alone.
    pub fn save_as(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.save_over(None, name, window, cx)
    }

    fn save_over(&mut self, seen: Option<RuleSet>, name: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.exclude_typed(window, cx) {
            return false;
        }
        let rules = RuleSet { name: name.trim().to_owned(), ..self.draft.clone() };
        match rule_library::save(seen.as_ref(), &rules, cx) {
            Ok(()) => {
                self.load(Some(rules), window, cx);
                true
            }
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                false
            }
        }
    }

    /// Deletes the rule set the draft started from and starts a new one.
    pub fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(seen) = self.seen.clone() else { return false };
        match rule_library::delete(&seen, cx) {
            Ok(()) => {
                self.load(None, window, cx);
                true
            }
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                false
            }
        }
    }

    /// Follows when the rule set is changed elsewhere. A draft with changes
    /// stays, and saving it then says that there is another version.
    fn follow_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(seen) = self.seen.clone().filter(|_| !self.is_changed(cx)) else { return };
        let current = rule_library::list(cx).iter().find(|rules| rules.name == seen.name).cloned();
        match current {
            Some(current) if current == seen => {}
            Some(current) => self.load(Some(current), window, cx),
            // The rules stay as they are, only no longer saved.
            None => self.seen = None,
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut RuleSet), cx: &mut Context<Self>) {
        change(&mut self.draft);
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }

    fn typed_in(&mut self, field: FolderField, cx: &mut Context<Self>) {
        if self.wrong_folder == Some(field) {
            self.wrong_folder = None;
        }
        self.changed(cx);
    }

    /// Adds the folder in the field to the excluded ones. Nothing may be left
    /// there when a search starts: the user would take it for excluded.
    /// Returns `false` if it is no folder below the searched one.
    fn exclude_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let typed = self.excluded.read(cx).value();
        if typed.trim().is_empty() {
            return true;
        }
        let Some(folder) = typed_folder(&typed) else {
            self.wrong_folder = Some(FolderField::Excluded);
            cx.notify();
            return false;
        };
        self.exclude(folder, cx);
        self.excluded.update(cx, |input, cx| input.set_value("", window, cx));
        true
    }

    fn exclude(&mut self, folder: String, cx: &mut Context<Self>) {
        let known = self.draft.excluded.iter().any(|known| known.to_lowercase() == folder.to_lowercase());
        if !known {
            self.draft.excluded.push(folder);
        }
        self.changed(cx);
    }

    /// Lets the user pick a folder below one that is searched.
    fn pick(&mut self, field: FolderField, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t(cx, "folder-pick")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = toast::chosen(paths, cx).await.and_then(|paths| paths.into_iter().next()) else { return };
            this.update_in(cx, |this, window, cx| {
                match (this.tops.iter().find_map(|top| picked_folder(top, &path)), field) {
                    (None, _) => this.wrong_folder = Some(field),
                    (Some(folder), FolderField::Excluded) => {
                        this.wrong_folder = None;
                        this.exclude(folder, cx);
                    }
                    (Some(folder), FolderField::Preferred) => {
                        this.wrong_folder = None;
                        this.preferred.update(cx, |input, cx| input.set_value(folder.clone(), window, cx));
                        this.change(|draft| draft.keep = Keep::InFolder(folder), cx);
                    }
                }
                cx.notify();
            })
            .ok(); // the window is closed
        })
        .detach();
    }

    /// What a choice in the form does.
    fn setter(
        &self,
        cx: &Context<Self>,
        change: impl Fn(&mut RuleSet) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.entity();
        move |_, cx| this.update(cx, |this, cx| this.change(&change, cx))
    }

    /// A field for a folder below the searched one, with what is wrong.
    fn render_folder_field(
        &self,
        folder: FolderField,
        button: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (input, id, pick, name) = match folder {
            FolderField::Excluded => (&self.excluded, "excluded-folder", "excluded-pick", "excluded-title"),
            FolderField::Preferred => (&self.preferred, "preferred-folder", "preferred-pick", "keep-folder"),
        };
        let empty = input.read(cx).value().trim().is_empty();
        let key = if empty && folder == FolderField::Preferred { "keep-folder-missing" } else { "folder-not-below" };
        let wrong = (self.wrong_folder == Some(folder)).then(|| problem(format!("{id}-problem"), t(cx, key), cx));
        let pick = (!self.tops.is_empty()).then(|| {
            Button::new(pick)
                .outline()
                .icon(IconName::Folder)
                .accessibility_label(t(cx, "folder-pick"))
                .tooltip(t(cx, "folder-pick"))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(folder, window, cx)))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(input).id(id).aria_label(t(cx, name))))
                    .children(button)
                    .children(pick),
            )
            .children(wrong)
    }

    fn render_files(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let kinds = [
            (FileKinds::All, "files-all"),
            (FileKinds::Images, "files-images"),
            (FileKinds::ImagesAndVideos, "files-images-videos"),
        ];
        let kinds = kinds.map(|(kind, key)| {
            Choice::new(t(cx, key), self.draft.files == kind, self.setter(cx, move |draft| draft.files = kind))
        });
        let mut sizes = vec![0, 100_000, 1_000_000, 10_000_000];
        if !sizes.contains(&self.draft.min_size) {
            sizes.push(self.draft.min_size);
            sizes.sort_unstable();
        }
        let sizes = sizes.into_iter().map(|size| {
            Choice::new(
                size_label(size, cx),
                self.draft.min_size == size,
                self.setter(cx, move |draft| draft.min_size = size),
            )
        });
        let sizes = sizes.collect();
        div()
            .flex()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(field(t(cx, "files-title"), dropdown("files", t(cx, "files-title"), kinds.into()))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(field(t(cx, "min-size-title"), dropdown("min-size", t(cx, "min-size-title"), sizes))),
            )
    }

    fn render_excluded(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let folders = self.draft.excluded.iter().enumerate().map(|(index, folder)| {
            let remove = t_args(cx, "excluded-remove", &[("folder", folder)]);
            div()
                .id(SharedString::from(format!("excluded-{index}")))
                .role(Role::ListItem)
                .test_support()
                .aria_label(folder.clone())
                .max_w_full()
                .flex()
                .items_center()
                .gap_1()
                .pl_2()
                .rounded(theme.radius)
                .bg(theme.secondary)
                .child(div().min_w_0().truncate().child(folder.clone()))
                .child(
                    Button::new(SharedString::from(format!("excluded-remove-{index}")))
                        .ghost()
                        .small()
                        .icon(IconName::X)
                        .accessibility_label(remove.clone())
                        .tooltip(remove)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change(
                                |draft| {
                                    draft.excluded.remove(index);
                                },
                                cx,
                            )
                        })),
                )
        });
        let folders: Vec<_> = folders.collect();
        let list = (!folders.is_empty()).then(|| {
            div()
                .id("excluded")
                .role(Role::List)
                .test_support()
                .aria_label(t(cx, "excluded-title"))
                .flex()
                .flex_wrap()
                .gap_2()
                .children(folders)
        });
        let add = Button::new("excluded-add")
            .outline()
            .icon(IconName::Plus)
            .label(t(cx, "excluded-add"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.exclude_typed(window, cx);
            }))
            .into_any_element();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_xs().child(t(cx, "excluded-title")))
            .children(list)
            .child(self.render_folder_field(FolderField::Excluded, Some(add), cx))
    }

    fn render_check(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let options = [
            (OneDriveCheck::Checksum, "check-checksum", "check-checksum-hint"),
            (OneDriveCheck::Bytes, "check-bytes", "check-bytes-hint"),
        ];
        let options = options.map(|(check, key, hint)| {
            let choose = self.setter(cx, move |draft| draft.onedrive_check = check);
            option(key, t(cx, key), Some(t(cx, hint)), self.draft.onedrive_check == check, cx, choose)
        });
        question("check", t(cx, "check-title"), options.into())
    }

    fn render_delete_in(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let options = [
            (DeleteIn::Source, "delete-source", None),
            (DeleteIn::Target, "delete-target", None),
            (DeleteIn::Ask, "delete-ask", Some("delete-ask-hint")),
        ];
        let options = options.map(|(side, key, hint)| {
            let choose = self.setter(cx, move |draft| draft.delete_in = side);
            option(key, t(cx, key), hint.map(|hint| t(cx, hint)), self.draft.delete_in == side, cx, choose)
        });
        let title = if self.shows == Shows::All { "delete-title-two" } else { "delete-title" };
        question("delete-in", t(cx, title), options.into())
    }

    fn render_keep(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let in_folder = matches!(self.draft.keep, Keep::InFolder(_));
        let typed = typed_folder(&self.preferred.read(cx).value()).unwrap_or_default();
        let options = [
            (Keep::Oldest, "keep-oldest"),
            (Keep::Newest, "keep-newest"),
            (Keep::InFolder(typed), "keep-folder"),
            (Keep::Ask, "keep-ask"),
        ];
        let mut rows = Vec::new();
        for (keep, key) in options {
            let folder = matches!(keep, Keep::InFolder(_));
            let chosen = if folder { in_folder } else { self.draft.keep == keep };
            let choose = self.setter(cx, move |draft| draft.keep = keep.clone());
            rows.push(option(key, t(cx, key), None, chosen, cx, choose));
            if folder && in_folder {
                let field = self.render_folder_field(FolderField::Preferred, None, cx);
                rows.push(div().pl_8().pb_2().child(field).into_any_element());
            }
        }
        let title = if self.shows == Shows::All { "keep-title-one" } else { "keep-title" };
        question("keep", t(cx, title), rows)
    }

    /// The rules in plain words, so that nobody deletes on the wrong side.
    fn meaning(&self, cx: &App) -> Vec<SharedString> {
        let two = match self.draft.delete_in {
            DeleteIn::Source => "means-delete-source",
            DeleteIn::Target => "means-delete-target",
            DeleteIn::Ask => "means-delete-ask",
        };
        let one = match &self.draft.keep {
            Keep::Oldest => t(cx, "means-keep-oldest"),
            Keep::Newest => t(cx, "means-keep-newest"),
            Keep::InFolder(folder) if folder.is_empty() => t(cx, "keep-folder-missing"),
            Keep::InFolder(folder) => t_args(cx, "means-keep-folder", &[("folder", folder)]),
            Keep::Ask => t(cx, "means-keep-ask"),
        };
        let mut lines = match self.shows {
            Shows::All => vec![t(cx, two), one],
            Shows::TwoPlaces => vec![t(cx, two)],
            Shows::OneFolder => vec![one],
        };
        lines.push(t(cx, "means-trash"));
        lines
    }

    fn render_meaning(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let title = t(cx, "means-title");
        let lines = self.meaning(cx);
        div()
            .id("meaning")
            .role(Role::Note)
            .test_support()
            .aria_label(format!("{title}: {}", lines.join(" ")))
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.accent)
            .text_color(theme.accent_foreground)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .children(lines)
    }
}

/// A size as the menu shows it, in the largest unit that keeps it exact.
fn size_label(size: u64, cx: &App) -> SharedString {
    let (key, unit) = match size {
        0 => return t(cx, "min-size-none"),
        _ if size.is_multiple_of(1_000_000) => ("size-mb", 1_000_000),
        _ if size.is_multiple_of(1_000) => ("size-kb", 1_000),
        _ => ("size-bytes", 1),
    };
    t_args(cx, key, &[("size", &(size / unit).to_string())])
}

/// A checkbox with an explanation below.
fn checkbox(
    id: &'static str,
    label: &'static str,
    hint: Option<&'static str>,
    checked: bool,
    cx: &App,
    set: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let hint = hint.map(|hint| div().pl_6().text_xs().text_color(cx.theme().muted_foreground).child(t(cx, hint)));
    div().child(Checkbox::new(id).label(t(cx, label)).checked(checked).on_click(set)).children(hint).into_any_element()
}

impl Render for RuleEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let column = || div().flex_1().min_w(px(270.)).flex().flex_col().gap_4();
        let matches = div()
            .child(div().pb_1().font_weight(FontWeight::SEMIBOLD).child(t(cx, "matches-title")))
            .child(div().text_color(muted).child(t(cx, "matches-text")));
        let shared = checkbox(
            "shared-folders",
            "shared-folders",
            None,
            self.draft.shared_folders,
            cx,
            cx.listener(|this, checked: &bool, _, cx| this.change(|draft| draft.shared_folders = *checked, cx)),
        );
        let dry_run = checkbox(
            "dry-run",
            "dry-run-first",
            Some("dry-run-first-hint"),
            self.draft.dry_run,
            cx,
            cx.listener(|this, checked: &bool, _, cx| this.change(|draft| draft.dry_run = *checked, cx)),
        );
        div()
            .flex()
            .flex_wrap()
            .gap_x_8()
            .gap_y_4()
            .child(
                column()
                    .child(matches)
                    .child(self.render_files(cx))
                    .child(self.render_excluded(cx))
                    .child(shared)
                    .child(self.render_check(cx)),
            )
            .child(
                column()
                    .when(self.shows != Shows::OneFolder, |el| el.child(self.render_delete_in(cx)))
                    .when(self.shows != Shows::TwoPlaces, |el| el.child(self.render_keep(cx)))
                    .child(dry_run)
                    .child(self.render_meaning(cx)),
            )
    }
}

//! Judging copies one by one: two of them side by side, and the user says
//! which one stays.
//!
//! The page has the window to itself and is always dark, since pictures look
//! best that way. As nothing is typed here, single keys work without a
//! modifier. A verdict only changes the result of the search, as a click in
//! the list of duplicates does: nothing is deleted before the dry run.

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::{EventEmitter, Hsla, KeyDownEvent, ObjectFit, StyledImage, img, size};
use unikat_core::compare::{Choice, FileId, Judging, Verdict};
use unikat_core::names;
use unikat_core::picture::PictureSize;

use super::duplicates::{folder_name, side_name};
use super::*;
use crate::previews::{self, Preview, Previews};
use crate::search_run::Finished;
use crate::theme::side_colors;

/// How many duplicates the strip at the bottom shows.
const STRIP: usize = 9;

/// How high the buttons are.
const KEY_HEIGHT: Pixels = px(44.);

/// Where the user wants to go from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    /// Back to the list of duplicates.
    Back,
    /// On with the next folder that has something to decide.
    NextFolder,
    DryRun,
}

/// What the keys and buttons do.
#[derive(Debug, Clone, Copy)]
enum Press {
    Judge(Choice),
    GoBack,
}

pub struct JudgePage {
    run: Entity<SearchRun>,
    previews: Entity<Previews>,
    duplicates: Entity<DuplicatesPage>,
    judging: Judging,
    /// What is judged here: the folder that was open.
    title: SharedString,
}

impl EventEmitter<Leave> for JudgePage {}

impl JudgePage {
    /// Starts to judge duplicates, by their positions in the result of the
    /// search, which has to be finished.
    pub fn new(
        run: Entity<SearchRun>,
        previews: Entity<Previews>,
        duplicates: Entity<DuplicatesPage>,
        positions: Vec<usize>,
        title: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        let judging = Judging::new(&run.read(cx).finished().expect("the search is finished").comparison, positions);
        cx.observe(&run, |_, _, cx| cx.notify()).detach();
        cx.observe(&previews, |_, _, cx| cx.notify()).detach();
        Self { run, previews, duplicates, judging, title }
    }

    fn press(&mut self, press: Press, cx: &mut Context<Self>) {
        self.run.update(cx, |run, cx| match press {
            Press::Judge(choice) => run.judge(&mut self.judging, choice, cx),
            Press::GoBack => run.unjudge(&mut self.judging, cx),
        });
        cx.notify();
    }

    /// Keys that are held down do nothing: they would judge pictures that
    /// nobody has seen.
    pub fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.is_held || event.keystroke.modifiers.modified() {
            return;
        }
        let press = match event.keystroke.key.as_str() {
            "left" => Press::Judge(Choice::Left),
            "right" => Press::Judge(Choice::Right),
            "b" => Press::Judge(Choice::All),
            "s" => Press::Judge(Choice::Skip),
            "z" => Press::GoBack,
            "escape" => return cx.emit(Leave::Back),
            _ => return,
        };
        cx.stop_propagation();
        self.press(press, cx);
    }

    /// The copies that will be looked at next.
    fn prepare(&mut self, cx: &mut Context<Self>) {
        let done = self.judging.verdicts().len();
        let copies = self.judging.current().unwrap_or_default();
        let soon = match self.judging.to_come() {
            0 => self.judging.duplicates().get(done + 1).map(|copies| &copies[..2]).unwrap_or_default(),
            to_come => &copies[copies.len() - to_come..][..1],
        };
        self.previews.update(cx, |previews, cx| {
            for &copy in soon {
                previews.prepare(copy, PictureSize::Large, cx);
            }
        });
    }

    fn preview(&self, file: FileId, size: PictureSize, cx: &mut Context<Self>) -> Option<Preview> {
        self.previews.update(cx, |previews, cx| previews.show(file, size, cx))
    }

    fn render_head(&self, finished: &Finished, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let title = match self.judging.current() {
            None => t(cx, "judge-done"),
            Some(copies) => {
                let name = finished.comparison.file(copies[0]).1.name();
                let key = if previews::is_picture(name) { "judge-title" } else { "judge-title-file" };
                let number = format::number(self.judging.verdicts().len() + 1, cx);
                let total = format::number(self.judging.duplicates().len(), cx);
                t_args(cx, key, &[("number", &number), ("total", &total)])
            }
        };
        let side = || div().flex_1().min_w_0().flex();
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_4()
            .px_6()
            .py_3()
            .child(
                side().child(
                    Button::new("judge-back")
                        .outline()
                        .icon(IconName::ArrowLeft)
                        .label(t(cx, "step-duplicates"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Leave::Back))),
                ),
            )
            .child(heading(title))
            .child(
                side().justify_end().child(
                    div()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis_start()
                        .text_color(theme.muted_foreground)
                        .child(self.title.clone()),
                ),
            )
    }

    /// One of the two copies. A click keeps it.
    fn render_copy(&self, choice: Choice, file: FileId, cx: &mut Context<Self>) -> AnyElement {
        let preview = self.preview(file, PictureSize::Large, cx);
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        let Some(finished) = run.finished() else { return div().into_any_element() };
        let (side, entry) = finished.comparison.file(file);
        let (id, keep) = match choice {
            Choice::Left => ("judge-left", "judge-keep-left"),
            _ => ("judge-right", "judge-keep-right"),
        };
        let folder = folder_name(names::parent(&entry.path), cx);
        let details = [("name", entry.name()), ("size", &format::size(entry.size, cx))];
        let date = format::date(entry.modified, cx);
        let details = t_args(cx, "judge-details", &[details[0], details[1], ("date", &date)]);
        let shared = finished.search.storage(side).is_some_and(|storage| storage.shared(entry));
        let shared = shared.then(|| t(cx, "found-shared"));
        // Within one folder there are no sides to tell apart.
        let tag = run.place(Side::Target).map(|_| side_name(side, cx));
        let color = side_colors(side, theme.mode).text;

        let mut label = format!("{}: ", t(cx, keep));
        for text in tag.iter().chain([&folder, &details]).chain(&shared) {
            label = format!("{label}{text}. ");
        }
        let (picture, retry) = match preview {
            Some(Preview::Ready(image)) => {
                (img(image).size_full().object_fit(ObjectFit::Contain).into_any_element(), None)
            }
            other => {
                let (text, again) = match other {
                    Some(Preview::Loading) => (Some(t(cx, "preview-loading")), false),
                    Some(Preview::Failed { why, again }) => (Some(why), again),
                    _ => (Some(t(cx, "preview-none")), false),
                };
                if let Some(text) = &text {
                    label = format!("{label}{text}");
                }
                let retry = again.then(|| {
                    Button::new((id, 1usize)).outline().small().label(t(cx, "preview-retry")).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.previews.update(cx, |previews, cx| previews.retry(file, PictureSize::Large, cx));
                        },
                    ))
                });
                let sign = previews::sign(entry.name()).large().text_color(theme.muted_foreground);
                let text = text.map(|text| div().max_w(px(360.)).text_center().child(text));
                (
                    div().flex().flex_col().items_center().gap_3().p_4().child(sign).children(text).into_any_element(),
                    retry,
                )
            }
        };
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id(id)
                    .pressable(cx)
                    .role(Role::Button)
                    .test_support()
                    .aria_label(label)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .border_4()
                    .border_color(color)
                    .rounded(theme.radius_lg)
                    .bg(theme.sidebar)
                    .cursor_pointer()
                    .child(picture)
                    .on_click(cx.listener(move |this, _, _, cx| this.press(Press::Judge(choice), cx))),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_start()
                    .gap_3()
                    .children(tag.map(|tag| {
                        div()
                            .flex_none()
                            .px_2()
                            .py_1()
                            .rounded(theme.radius)
                            .bg(color)
                            .text_color(theme.primary_foreground)
                            .font_weight(FontWeight::BOLD)
                            .child(tag)
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis_start()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(folder),
                            )
                            .child(div().text_color(theme.muted_foreground).child(details))
                            .children(shared.map(|shared| div().text_color(theme.warning).child(shared))),
                    )
                    .children(retry),
            )
            .into_any_element()
    }

    /// What the choice is about.
    fn hint(&self, copies: usize, cx: &App) -> SharedString {
        if copies == 2 {
            return t(cx, "judge-hint-two");
        }
        let key = match (self.judging.has_chosen(), self.judging.to_come()) {
            (false, _) => "judge-hint-first",
            (true, 0) => "judge-hint-last",
            (true, _) => "judge-hint-next",
        };
        t_args(cx, key, &[("count", &copies.to_string())])
    }

    fn render_pair(&self, [left, right]: [FileId; 2], copies: usize, cx: &mut Context<Self>) -> AnyElement {
        let pictures = [(Choice::Left, left), (Choice::Right, right)];
        let pictures = pictures.map(|(choice, file)| self.render_copy(choice, file, cx));
        let theme = cx.theme().clone();
        let color = |file, cx: &App| {
            let finished = self.run.read(cx).finished();
            finished.map(|finished| side_colors(finished.comparison.file(file).0, theme.mode).text)
        };
        let all = match copies {
            2 => t(cx, "judge-keep-both"),
            _ => t_args(cx, "judge-keep-all", &[("count", &copies.to_string())]),
        };
        let buttons = [
            self.render_keep(Choice::Left, color(left, cx), cx),
            self.render_button("judge-undo", t(cx, "judge-undo"), "Z", Press::GoBack, cx),
            self.render_button("judge-keep-all", all, "B", Press::Judge(Choice::All), cx),
            self.render_button("judge-skip", t(cx, "judge-skip"), "S", Press::Judge(Choice::Skip), cx),
            self.render_keep(Choice::Right, color(right, cx), cx),
        ];
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex_1().min_h_0().flex().gap_6().px_6().children(pictures))
            .child(
                div()
                    .id("judge-hint")
                    .role(Role::Note)
                    .test_support()
                    .aria_label(self.hint(copies, cx))
                    .flex_none()
                    .px_6()
                    .text_center()
                    .text_color(theme.muted_foreground)
                    .child(self.hint(copies, cx)),
            )
            .child(div().flex_none().flex().flex_wrap().justify_center().gap_3().px_6().pb_3().children(buttons))
            .into_any_element()
    }

    /// Keeps a side, in the color it has. The arrow is its key.
    fn render_keep(&self, choice: Choice, color: Option<Hsla>, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let is_left = choice == Choice::Left;
        let id = if is_left { "judge-keep-left" } else { "judge-keep-right" };
        let label = t(cx, id);
        div()
            .id(id)
            .pressable(cx)
            .role(Role::Button)
            .test_support()
            .aria_label(label.clone())
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .h(KEY_HEIGHT)
            .min_w(px(170.))
            .px_4()
            .rounded(theme.radius)
            .bg(color.unwrap_or(theme.primary))
            .text_color(theme.primary_foreground)
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|el| el.opacity(0.9))
            .when(is_left, |el| el.child(Icon::new(IconName::ArrowLeft)))
            .child(label)
            .when(!is_left, |el| el.child(Icon::new(IconName::ArrowRight)))
            .on_click(cx.listener(move |this, _, _, cx| this.press(Press::Judge(choice), cx)))
            .into_any_element()
    }

    /// A button that shows its key.
    fn render_button(
        &self,
        id: &'static str,
        label: SharedString,
        key: &'static str,
        press: Press,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let key = div().text_xs().px_1p5().py_0p5().rounded(px(4.)).bg(theme.accent).child(key);
        Button::new(id)
            .outline()
            .h(KEY_HEIGHT)
            .label(label)
            .child(key)
            .disabled(matches!(press, Press::GoBack) && !self.judging.can_go_back())
            .on_click(cx.listener(move |this, _, _, cx| this.press(press, cx)))
            .into_any_element()
    }

    /// How many stay where, in a sentence.
    fn summary(&self, finished: &Finished, cx: &App) -> SharedString {
        let two = self.run.read(cx).place(Side::Target).is_some();
        let key = |verdict: &Verdict| match verdict {
            Verdict::One(copy) if two => match finished.comparison.file(*copy).0 {
                Side::Source => "judge-sum-source",
                Side::Target => "judge-sum-target",
            },
            Verdict::One(_) => "judge-sum-one",
            Verdict::All => "judge-sum-all",
            Verdict::Open => "judge-sum-open",
        };
        let keys = ["judge-sum-source", "judge-sum-target", "judge-sum-one", "judge-sum-all", "judge-sum-open"];
        let parts = keys.into_iter().filter_map(|part| {
            let count = self.judging.verdicts().iter().filter(|verdict| key(verdict) == part).count();
            (count > 0).then(|| t_args(cx, part, &[("count", &count.to_string())]).to_string())
        });
        format!("{}. {}", parts.collect::<Vec<_>>().join(", "), t(cx, "judge-nothing-deleted")).into()
    }

    fn render_done(&self, finished: &Finished, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let count = self.judging.duplicates().len().to_string();
        let title = t_args(cx, "judge-done-title", &[("count", &count)]);
        let summary = self.summary(finished, cx);
        let next = self.duplicates.read(cx).next_to_judge(cx).map(|folder| {
            Button::new("judge-next-folder")
                .outline()
                .icon(IconName::Folder)
                .label(t_args(cx, "judge-next-folder", &[("folder", &folder)]))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Leave::NextFolder)))
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_6()
            .text_center()
            .child(div().text_3xl().font_weight(FontWeight::BOLD).child(title.clone()))
            .child(
                div()
                    .id("judge-summary")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(format!("{title}. {summary}"))
                    .max_w(px(520.))
                    .text_color(theme.muted_foreground)
                    .child(summary),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_3()
                    .child(
                        Button::new("judge-undo")
                            .outline()
                            .label(t(cx, "judge-undo-last"))
                            .on_click(cx.listener(|this, _, _, cx| this.press(Press::GoBack, cx))),
                    )
                    .children(next)
                    .child(
                        Button::new("judge-dry-run")
                            .primary()
                            .icon(IconName::ListChecks)
                            .label(t(cx, "found-dry-run"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Leave::DryRun))),
                    ),
            )
            .into_any_element()
    }

    /// The last ones, the current one and the next ones, with their verdicts.
    fn render_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all = self.judging.duplicates();
        let current = self.judging.verdicts().len();
        let start = current.saturating_sub(STRIP / 2).min(all.len().saturating_sub(STRIP));
        let shown = (start..all.len()).take(STRIP);
        let entries: Vec<_> = shown.map(|i| self.render_judged(i, all[i][0], cx)).collect();
        div()
            .id("judge-strip")
            .role(Role::List)
            .test_support()
            .aria_label(t(cx, "judge-strip"))
            .flex_none()
            .flex()
            .justify_center()
            .gap_2()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .children(entries)
    }

    fn render_judged(&self, index: usize, file: FileId, cx: &mut Context<Self>) -> AnyElement {
        let preview = self.preview(file, PictureSize::Small, cx);
        let theme = cx.theme().clone();
        let run = self.run.read(cx);
        let Some(finished) = run.finished() else { return div().into_any_element() };
        let name = finished.comparison.file(file).1.name();
        let verdict = self.judging.verdicts().get(index);
        let is_current = index == self.judging.verdicts().len();
        let (word, color): (_, Option<Hsla>) = match verdict {
            Some(Verdict::One(copy)) => {
                let side = finished.comparison.file(*copy).0;
                let word = match run.place(Side::Target) {
                    Some(_) => side_name(side, cx),
                    None => t(cx, "judge-word-one"),
                };
                (word, Some(side_colors(side, theme.mode).text))
            }
            Some(Verdict::All) => (t(cx, "judge-word-all"), Some(theme.muted_foreground)),
            Some(Verdict::Open) => (t(cx, "judge-word-open"), Some(theme.muted_foreground)),
            None if is_current => (t(cx, "judge-word-now"), Some(theme.foreground)),
            None => (SharedString::default(), None),
        };
        let label = if word.is_empty() { name.to_owned() } else { format!("{name}: {word}") };
        div()
            .id(("judged", index))
            .role(Role::ListItem)
            .test_support()
            .aria_label(label)
            .w(px(84.))
            .flex_none()
            .child(
                div()
                    .border_3()
                    .border_color(color.unwrap_or_else(gpui_kit::transparent_black))
                    .rounded(theme.radius)
                    .when(color.is_none(), |el| el.opacity(0.45))
                    .child(previews::thumbnail(preview.as_ref(), name, size(px(78.), px(48.)), cx)),
            )
            .child(
                // Keeps its height without a word.
                div()
                    .h_5()
                    .text_xs()
                    .text_center()
                    .truncate()
                    .text_color(color.unwrap_or(theme.foreground))
                    .child(word),
            )
            .into_any_element()
    }
}

impl Render for JudgePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The one that is needed now comes first.
        let content = self.judging.pair().map(|pair| {
            let copies = self.judging.current().map_or(0, <[_]>::len);
            self.render_pair(pair, copies, cx)
        });
        self.prepare(cx);
        let strip = self.render_strip(cx).into_any_element();
        let cx = &*cx;
        let page = div().id("judge").size_full().flex().flex_col();
        let Some(finished) = self.run.read(cx).finished() else { return page };
        page.child(self.render_head(finished, cx))
            .child(content.unwrap_or_else(|| self.render_done(finished, cx)))
            .child(strip)
    }
}

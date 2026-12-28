//! The dialog that finds a folder on the other side by what is in it.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::progress::Progress;
use unikat_core::compare::FolderHit;

use super::dry_run::count_text;
use super::duplicates::folder_name;
use super::*;

/// So many hits are shown. Further ones hold hardly any of the files.
const SHOWN: usize = 50;

type Chosen = Rc<dyn Fn(&str, &mut App)>;

struct FolderSearch {
    /// Where the folder is that is looked for.
    side: Side,
    path: String,
    /// How many files are in it.
    files: usize,
    hits: Vec<FolderHit>,
    chosen: Chosen,
}

/// Shows where the files of a folder are on the other side. The user can
/// choose one of the folders there.
pub(super) fn open(
    run: &Entity<SearchRun>,
    (side, path): (Side, &str),
    files: usize,
    window: &mut Window,
    cx: &mut App,
    chosen: impl Fn(&str, &mut App) + 'static,
) {
    let Some(finished) = run.read(cx).finished() else { return };
    let hits = finished.comparison.find_folder(side, path);
    let search = cx.new(|_| FolderSearch { side, path: path.to_owned(), files, hits, chosen: Rc::new(chosen) });
    let title = if side == Side::Source { "folders-find-title-target" } else { "folders-find-title-source" };
    window.open_dialog(cx, move |dialog, _, cx| dialog.title(t(cx, title)).w(px(620.)).child(search.clone()));
}

/// How many of the files a folder has, in percent. Only all of them are 100.
fn percent(common: usize, files: usize) -> usize {
    common * 100 / files.max(1)
}

impl FolderSearch {
    fn render_hit(&self, i: usize, hit: &FolderHit, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let name = folder_name(&hit.path, cx);
        let percent = percent(hit.common, self.files);
        let details = if hit.common == 0 {
            t(cx, "folders-find-name-only")
        } else {
            let common = format::number(hit.common, cx);
            t_args(cx, "folders-find-common", &[("common", &common), ("count", &self.files.to_string())])
        };
        let choose = t(cx, "folders-find-choose");
        let path = hit.path.clone();
        div()
            .id(("folder-hit", i))
            .role(Role::ListItem)
            .test_support()
            .aria_label(format!("{name}. {details}, {percent} %"))
            .flex()
            .items_center()
            .gap_4()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(details))
                    .children((hit.common > 0).then(|| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    Progress::new(("folder-hit-bar", i))
                                        .value(percent as f32)
                                        .accessibility_label(name.clone()),
                                ),
                            )
                            .child(div().flex_none().text_xs().child(format!("{percent} %")))
                    })),
            )
            .child(
                Button::new(("folder-hit-choose", i))
                    .when(i == 0 && hit.common > 0, ButtonVariants::primary)
                    .when(i > 0 || hit.common == 0, Button::outline)
                    .accessibility_label(format!("{choose}: {name}"))
                    .label(choose)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.close_dialog(cx);
                        (this.chosen)(&path, cx);
                    })),
            )
    }
}

impl Render for FolderSearch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let name = folder_name(&self.path, cx);
        let text = t_args(cx, "folders-find-text", &[("name", &name), ("count", &self.files.to_string())]);
        let hits = self.hits.iter().take(SHOWN).enumerate();
        let hits: Vec<_> = hits.map(|(i, hit)| self.render_hit(i, hit, cx).into_any_element()).collect();
        let more = self.hits.len().saturating_sub(SHOWN);
        let content = if hits.is_empty() {
            let none = t(cx, "folders-find-none");
            div().id("folder-hits-none").role(Role::Note).test_support().aria_label(none.clone()).child(none)
        } else {
            div()
                .id("folder-hits")
                .role(Role::List)
                .test_support()
                .aria_label(t(cx, if self.side == Side::Source { "side-target" } else { "side-source" }))
                .max_h(px(420.))
                .overflow_y_scroll()
                .children(hits)
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_color(muted).child(text))
            .child(content)
            .children((more > 0).then(|| div().text_color(muted).child(count_text("folders-find-more", more, cx))))
            .child(
                div().flex().justify_end().child(
                    Button::new("folder-search-cancel")
                        .outline()
                        .label(t(cx, "cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
            )
    }
}

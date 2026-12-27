//! The dialog for choosing a folder in OneDrive. For folders on this computer
//! there is the one of the system.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, WindowExt};
use gpui_kit::{
    AnyElement, App, AppContext, Context, FontWeight, IntoElement, ParentElement, Render, Role, SharedString, Styled,
    Task, TestSupportExt, Window, div, prelude::*, px,
};
use unikat_core::Error;
use unikat_core::place::AccountId;

use crate::a11y::Pressable;
use crate::controls::problem;
use crate::i18n::t;
use crate::{accounts, background};

type Chosen = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// What is known about the folders in the open one.
enum Listing {
    Loading(#[allow(dead_code, reason = "dropping it stops asking")] Task<()>),
    Folders(Vec<String>),
    Failed(SharedString),
}

struct FolderPicker {
    account: AccountId,
    /// The open folder, as in [`Place::OneDrive`](unikat_core::place::Place).
    folder: String,
    listing: Listing,
    chosen: Chosen,
}

/// Lets the user choose a folder of an account, starting at `folder`.
pub fn open(
    account: AccountId,
    folder: String,
    window: &mut Window,
    cx: &mut App,
    chosen: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    let picker = cx.new(|cx| {
        let mut picker =
            FolderPicker { account, folder: String::new(), listing: Listing::Folders(vec![]), chosen: Rc::new(chosen) };
        picker.enter(folder, cx);
        picker
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog.title(t(cx, "folder-picker-title")).w(px(480.)).child(picker.clone())
    });
}

impl FolderPicker {
    fn enter(&mut self, folder: String, cx: &mut Context<Self>) {
        self.folder = folder.clone();
        cx.notify();
        let Some(onedrive) = accounts::onedrive(cx) else {
            self.listing = Listing::Failed(t(cx, "accounts-unavailable"));
            return;
        };
        let account = self.account.clone();
        let folders = background::run(async move { onedrive.folders(&account, &folder).await });
        self.listing = Listing::Loading(cx.spawn(async move |this, cx| {
            let result = folders.await;
            this.update(cx, |this, cx| {
                this.listing = match result {
                    Ok(folders) => Listing::Folders(folders),
                    Err(Error::Gone(_)) => Listing::Failed(t(cx, "place-gone")),
                    Err(error) => Listing::Failed(accounts::describe(&error, cx)),
                };
                cx.notify();
            })
            .ok(); // the dialog is closed
        }));
    }

    /// The way from the top to the open folder.
    fn render_path(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let mut steps = vec![(t(cx, "folder-picker-top"), String::new())];
        for name in self.folder.split('/').filter(|name| !name.is_empty()) {
            let above = &steps.last().expect("starts with the top").1;
            let path = if above.is_empty() { name.to_owned() } else { format!("{above}/{name}") };
            steps.push((SharedString::from(name.to_owned()), path));
        }
        let last = steps.len() - 1;
        let steps = steps.into_iter().enumerate().map(|(index, (name, path))| {
            div()
                .id(SharedString::from(format!("folder-step-{index}")))
                .pressable(cx)
                .role(Role::Link)
                .test_support()
                .aria_label(name.clone())
                .px_1()
                .rounded(theme.radius)
                .cursor_pointer()
                .when(index == last, |el| el.font_weight(FontWeight::SEMIBOLD))
                .hover(|el| el.bg(theme.secondary))
                .child(if index == 0 { name } else { format!("/ {name}").into() })
                .on_click(cx.listener(move |this, _, _, cx| this.enter(path.clone(), cx)))
        });
        div().flex().flex_wrap().items_center().children(steps.collect::<Vec<_>>())
    }

    fn render_listing(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let note = |key| div().p_2().text_color(theme.muted_foreground).child(t(cx, key)).into_any_element();
        let folders = match &self.listing {
            Listing::Loading(_) => return note("folder-picker-loading"),
            Listing::Failed(details) => return problem("folder-picker-problem", details.clone(), cx),
            Listing::Folders(folders) if folders.is_empty() => return note("folder-picker-none"),
            Listing::Folders(folders) => folders.clone(),
        };
        let rows = folders.into_iter().enumerate().map(|(index, name)| {
            let path = if self.folder.is_empty() { name.clone() } else { format!("{}/{name}", self.folder) };
            div()
                .id(SharedString::from(format!("folder-{index}")))
                .pressable(cx)
                .role(Role::Link)
                .test_support()
                .aria_label(name.clone())
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1p5()
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(|el| el.bg(theme.list_hover))
                .child(Icon::new(IconName::Folder).flex_none().text_color(theme.muted_foreground))
                .child(div().min_w_0().truncate().child(name))
                .on_click(cx.listener(move |this, _, _, cx| this.enter(path.clone(), cx)))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }
}

impl Render for FolderPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only a folder that was read is sure to be there.
        let ready = matches!(self.listing, Listing::Folders(_));
        let choose = Button::new("folder-picker-choose").primary().label(t(cx, "folder-picker-choose"));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.render_path(cx))
            .child(
                div()
                    .id("folder-picker-list")
                    .role(Role::Group)
                    .test_support()
                    .aria_label(t(cx, "folder-picker-title"))
                    .h(px(300.))
                    .overflow_y_scroll()
                    .child(self.render_listing(cx)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("folder-picker-cancel")
                            .outline()
                            .label(t(cx, "cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(choose.disabled(!ready).on_click(cx.listener(|this, _, window, cx| {
                        let (chosen, folder) = (this.chosen.clone(), this.folder.clone());
                        window.close_dialog(cx);
                        window.defer(cx, move |window, cx| chosen(folder, window, cx));
                    }))),
            )
    }
}

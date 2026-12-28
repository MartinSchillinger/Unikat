//! The sidebar: searches, places, rule sets and settings.

use gpui_kit::component::button::Button;
use gpui_kit::img;

use super::*;

const WIDTH: Pixels = px(248.);

impl MainWindow {
    pub(super) fn render_sidebar(&self, _: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let label = |text| {
            div()
                .px_2()
                .pt_4()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(text)
        };
        let brand = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .pb_4()
            .text_lg()
            .font_weight(FontWeight::BOLD)
            .child(img(theme::logo_mark(theme.mode)).size_6().flex_none())
            .child(t(cx, "app-title"));
        let place = |icon, name: SharedString, details: SharedString| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .child(Icon::new(icon).flex_none().text_color(theme.muted_foreground))
                .child(
                    div()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(name))
                        .child(div().text_xs().text_color(theme.muted_foreground).child(details)),
                )
        };
        let onedrive: Vec<_> = crate::accounts::list(cx)
            .iter()
            .map(|account| place(IconName::Cloud, crate::accounts::name(account, cx), accounts::details(account, cx)))
            .collect();
        let computer = place(IconName::Monitor, t(cx, "place-computer"), t(cx, "place-computer-hint"));
        // Without an account, this is the way to the first one.
        let add = onedrive
            .is_empty()
            .then(|| self.render_entry("nav-accounts", IconName::Cloud, "account-add", Page::Settings, cx));
        div()
            .id("sidebar")
            .role(Role::Navigation)
            .test_support()
            .aria_label(t(cx, "sidebar-label"))
            .w(WIDTH)
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .p_3()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(brand)
            .child(
                Button::new("new-search")
                    .outline()
                    .icon(IconName::Plus)
                    .label(t(cx, "search-new"))
                    .on_click(cx.listener(|this, _, window, cx| this.new_search(window, cx))),
            )
            .child(label(t(cx, "searches-title")))
            .child(match self.search_title(cx) {
                Some(title) => {
                    let page = Page::Search(Step::Duplicates);
                    self.render_named_entry("nav-search", IconName::Search, title, page, cx).into_any_element()
                }
                None => {
                    div().px_2().text_color(theme.muted_foreground).child(t(cx, "searches-none")).into_any_element()
                }
            })
            .child(label(t(cx, "places-title")))
            .children(onedrive)
            .child(computer)
            .children(add)
            .child(div().flex_1())
            .child(self.render_entry("nav-logs", IconName::ScrollText, "logs-title", Page::Logs, cx))
            .child(self.render_entry("nav-rules", IconName::SlidersHorizontal, "rules-title", Page::Rules, cx))
            .child(self.render_entry("nav-settings", IconName::Settings, "settings-title", Page::Settings, cx))
    }

    fn render_entry(
        &self,
        id: &'static str,
        icon: IconName,
        name: &'static str,
        page: Page,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        self.render_named_entry(id, icon, t(cx, name), page, cx)
    }

    fn render_named_entry(
        &self,
        id: &'static str,
        icon: IconName,
        name: SharedString,
        page: Page,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let active = self.page == page;
        div()
            .id(id)
            .pressable(cx)
            .role(Role::Link)
            .test_support()
            .aria_label(name.clone())
            .aria_selected(active)
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_2()
            .rounded(theme.radius)
            .cursor_pointer()
            .when(active, |el| {
                el.bg(theme.sidebar_accent)
                    .text_color(theme.sidebar_accent_foreground)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |el| el.hover(|el| el.bg(theme.secondary)))
            .child(Icon::new(icon).flex_none())
            .child(div().min_w_0().truncate().child(name))
            .on_click(cx.listener(move |this, _, _, cx| this.show(page, cx)))
    }
}

//! The OneDrive accounts in the settings: adding, signing in again, signing
//! out, and the right to search folders that others have shared.

use gpui_kit::ClipboardItem;
use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use unikat_core::onedrive::{Access, Account};

use super::*;
use crate::accounts::{self, Status};

/// What an account's line says below its name: the address, and what is
/// wrong with it.
pub(super) fn details(account: &Account, cx: &App) -> SharedString {
    let problem = match accounts::status(&account.id, cx) {
        Status::SignedIn | Status::Unknown => return account.email.clone().into(),
        Status::SignedOut => t(cx, "account-signed-out"),
        Status::Unreachable(_) => t(cx, "account-unreachable"),
    };
    format!("{} · {problem}", account.email).into()
}

pub(super) fn render(cx: &mut App) -> AnyElement {
    let theme = cx.theme().clone();
    let title = t(cx, "accounts-title");
    let note = |text: SharedString| div().text_color(theme.muted_foreground).child(text);
    let list = accounts::list(cx);
    let rows: Vec<_> = list.iter().map(|account| render_account(account, cx)).collect();
    let unknown = accounts::unknown(cx);
    div()
        .id("accounts")
        .role(Role::Group)
        .test_support()
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .when(list.is_empty(), |el| el.child(note(t(cx, "accounts-none"))))
        .children(rows)
        .when(unknown > 0, |el| {
            el.child(note(crate::i18n::t_args(cx, "accounts-unknown", &[("count", &unknown.to_string())])))
        })
        .children(render_admin_consent(cx))
        .child(render_adding(cx))
        .into_any_element()
}

fn render_account(account: &Account, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let id = &account.id.0;
    let status = accounts::status(&account.id, cx);
    let busy = accounts::is_signing_in(cx);
    let name = accounts::name(account, cx);
    // Two accounts of one kind have the same buttons.
    let labelled = |label: &SharedString| SharedString::from(format!("{label}: {name} {}", account.email));
    let access = if account.shared_access { Access::Shared } else { Access::Own };
    let sign_in = |button: &str, label: &'static str, access| {
        let (account, label) = (account.clone(), t(cx, label));
        Button::new(SharedString::from(format!("{button}-{id}")))
            .outline()
            .accessibility_label(labelled(&label))
            .label(label)
            .disabled(busy)
            .on_click(move |_, _, cx| accounts::sign_in(access, Some(account.clone()), cx))
    };
    let sign_out = {
        let (id, label) = (account.id.clone(), t(cx, "account-sign-out"));
        Button::new(SharedString::from(format!("account-sign-out-{}", id.0)))
            .outline()
            .accessibility_label(labelled(&label))
            .label(label)
            .disabled(busy)
            .on_click(move |_, _, cx| accounts::sign_out(id.clone(), cx))
    };
    let check = {
        let (id, label) = (account.id.clone(), t(cx, "account-check"));
        Button::new(SharedString::from(format!("account-check-{}", id.0)))
            .outline()
            .accessibility_label(labelled(&label))
            .label(label)
            .disabled(busy)
            .on_click(move |_, _, cx| accounts::check_one(id.clone(), cx))
    };
    let problem = match &status {
        Status::Unreachable(reason) => Some(reason.clone()),
        _ => None,
    };
    let shared = t(cx, if account.shared_access { "account-shared-allowed" } else { "account-shared-hint" });
    div()
        .flex()
        .gap_3()
        .child(Icon::new(IconName::Cloud).mt_0p5().flex_none().text_color(theme.muted_foreground))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .child(div().font_weight(FontWeight::MEDIUM).child(name.clone()))
                        .child(div().text_color(theme.muted_foreground).child(details(account, cx)))
                        .children(problem.clone().map(|reason| div().child(reason)))
                        .child(div().text_xs().text_color(theme.muted_foreground).child(shared)),
                )
                // Without a registration at Microsoft, none of them can work.
                .when(accounts::onedrive(cx).is_some(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .when(problem.is_some(), |el| el.child(check))
                            .when(status == Status::SignedOut, |el| {
                                el.child(sign_in("account-sign-in", "account-sign-in-again", access))
                            })
                            .when(!account.shared_access, |el| {
                                el.child(sign_in("account-shared", "account-shared-allow", Access::Shared))
                            })
                            .child(sign_out),
                    )
                }),
        )
        .into_any_element()
}

/// What to do when only an administrator can allow Unikat.
fn render_admin_consent(cx: &App) -> Option<AnyElement> {
    let url = accounts::admin_consent(cx)?;
    let theme = cx.theme();
    let text = t(cx, "account-admin-consent");
    let link = SharedString::from(url.to_string());
    let copied = link.to_string();
    let element = div()
        .id("admin-consent")
        .role(Role::Alert)
        .test_support()
        .aria_label(text.clone())
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(theme.radius)
        .bg(theme.secondary)
        .child(text)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("admin-consent-open")
                        .outline()
                        .label(t(cx, "account-admin-consent-open"))
                        .on_click(move |_, _, cx| cx.open_url(&link)),
                )
                .child(
                    Button::new("admin-consent-copy")
                        .outline()
                        .label(t(cx, "account-copy-link"))
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))),
                ),
        );
    Some(element.into_any_element())
}

/// The button for another account, or how to go on in the browser.
fn render_adding(cx: &App) -> AnyElement {
    let theme = cx.theme();
    if accounts::onedrive(cx).is_none() {
        return div().text_color(theme.muted_foreground).child(t(cx, "accounts-unavailable")).into_any_element();
    }
    if !accounts::is_signing_in(cx) {
        let add = Button::new("account-add")
            .primary()
            .icon(IconName::Plus)
            .label(t(cx, "account-add"))
            .on_click(|_, _, cx| accounts::sign_in(Access::Own, None, cx));
        return div().flex().child(add).into_any_element();
    }
    let waiting = t(cx, "account-waiting");
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().id("account-waiting").role(Role::Status).test_support().aria_label(waiting.clone()).child(waiting))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(accounts::sign_in_url(cx).map(|url| {
                    // For a browser that did not open, or another one.
                    Button::new("account-copy-link")
                        .outline()
                        .label(t(cx, "account-copy-link"))
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.to_string())))
                }))
                .child(
                    Button::new("account-cancel")
                        .outline()
                        .label(t(cx, "account-cancel"))
                        .on_click(|_, _, cx| accounts::cancel_sign_in(cx)),
                ),
        )
        .into_any_element()
}

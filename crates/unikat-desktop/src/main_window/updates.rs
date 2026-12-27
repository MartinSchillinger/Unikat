//! Looks for new versions, offers them in a bar at the top of the window,
//! and installs them when the user wants it.

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::{Entity, Task};

use super::*;
use crate::i18n::t_args;
use crate::update::{self, Available, InstallKind, UpdateSource};

/// What is going on with updates, besides a newer version being known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Checking,
    UpToDate,
    CheckFailed(String),
    Installing,
    InstallFailed(String),
}

pub struct Updates {
    /// Installing ends Unikat, so it has to wait for this.
    deletion: Entity<Deletion>,
    /// Whether Unikat installs an update itself. Tests change it.
    pub kind: InstallKind,
    /// A version newer than this one.
    found: Option<Available>,
    /// The user does not want to hear about it now.
    postponed: bool,
    activity: Activity,
    work: Task<()>,
    _regularly: Option<Task<()>>,
}

impl Updates {
    /// Looks for updates soon and then regularly, if there is a source.
    pub fn new(deletion: Entity<Deletion>, cx: &mut Context<Self>) -> Self {
        cx.observe(&deletion, |_, _, cx| cx.notify()).detach();
        let regularly = cx.has_global::<UpdateSource>().then(|| {
            cx.spawn(async move |this, cx| {
                let mut wait = update::FIRST_CHECK_DELAY;
                loop {
                    cx.background_executor().timer(wait).await;
                    if this.update(cx, |this, cx| this.check(false, cx)).is_err() {
                        return; // the window is closed
                    }
                    wait = update::CHECK_INTERVAL;
                }
            })
        });
        Self {
            deletion,
            kind: InstallKind::detect(),
            found: None,
            postponed: false,
            activity: Activity::Idle,
            work: Task::ready(()),
            _regularly: regularly,
        }
    }

    pub fn activity(&self) -> &Activity {
        &self.activity
    }

    /// Looks for a newer version now. When the user `asked`, Unikat tells
    /// what came of it, and offers a version again that was put off.
    fn check(&mut self, asked: bool, cx: &mut Context<Self>) {
        let Some(source) = cx.try_global::<UpdateSource>().cloned() else { return };
        if matches!(self.activity, Activity::Checking | Activity::Installing) {
            return;
        }
        let before = std::mem::replace(&mut self.activity, Activity::Checking);
        let checked = cx.background_spawn(async move { update::check(&source) });
        self.work = cx.spawn(async move |this, cx| {
            let result = checked.await;
            this.update(cx, |this, cx| {
                this.activity = match result {
                    Ok(Some(found)) => {
                        tracing::info!(version = %found.version, "there is a newer version");
                        let known = this.found.as_ref().is_some_and(|known| known.version == found.version);
                        this.postponed &= known && !asked;
                        this.found = Some(found);
                        match before {
                            // Why it failed stays until the next attempt.
                            Activity::InstallFailed(_) if known && !asked => before,
                            _ => Activity::Idle,
                        }
                    }
                    Ok(None) => {
                        this.found = None;
                        Activity::UpToDate
                    }
                    // The next check comes by itself. Offline is no news.
                    Err(error) if !asked => {
                        tracing::info!(%error, "could not look for updates");
                        before
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not look for updates");
                        Activity::CheckFailed(error)
                    }
                };
                cx.notify();
            })
            .ok(); // the window is closed
        });
        cx.notify();
    }

    /// Hides the bar until a newer version comes out.
    fn postpone(&mut self, cx: &mut Context<Self>) {
        self.postponed = true;
        self.activity = Activity::Idle;
        cx.notify();
    }

    /// Downloads, verifies and installs the update, then restarts Unikat.
    /// Copies that cannot update themselves open the download page instead.
    fn install(&mut self, cx: &mut Context<Self>) {
        let Some(found) = self.found.clone() else { return };
        if self.kind == InstallKind::Manual {
            cx.open_url(update::RELEASES_URL);
            return;
        }
        // On Windows the setup ends Unikat at once, in the middle of a file.
        if self.activity == Activity::Installing || self.deletion.read(cx).is_busy() {
            return;
        }
        self.deletion.update(cx, |deletion, _| deletion.set_held(true));
        // A check that is still running is given up: `work` is replaced.
        tracing::info!(version = %found.version, "updating");
        self.activity = Activity::Installing;
        self.postponed = false;
        let installed = cx.background_spawn(async move {
            let package = update::download(&found)?;
            update::install(&found, package)
        });
        self.work = cx.spawn(async move |this, cx| {
            let result = installed.await;
            this.update(cx, |this, cx| match result {
                // On Windows the setup has already taken over.
                Ok(()) => {
                    tracing::info!("the update is installed, restarting");
                    if let Some(program) = update::restart_path() {
                        cx.set_restart_path(program);
                    }
                    cx.restart();
                }
                Err(error) => {
                    tracing::warn!(%error, "the update failed");
                    this.activity = Activity::InstallFailed(error);
                    this.deletion.update(cx, |deletion, _| deletion.set_held(false));
                    cx.notify();
                }
            })
            .ok(); // the window is closed
        });
        cx.notify();
    }

    /// What the user should know, in words.
    fn message(&self, cx: &App) -> Option<SharedString> {
        let version = self.found.as_ref().map(|found| found.version.as_str());
        if version.is_some() && self.waits(cx) {
            return Some(t(cx, "run-update-waits"));
        }
        Some(match (&self.activity, version) {
            (Activity::Installing, Some(version)) => t_args(cx, "update-installing", &[("version", version)]),
            (Activity::InstallFailed(error), _) => t_args(cx, "update-failed", &[("details", error)]),
            (Activity::CheckFailed(error), _) => t_args(cx, "update-check-failed", &[("details", error)]),
            (Activity::Checking, None) => t(cx, "update-checking"),
            (Activity::UpToDate, None) => t(cx, "update-none"),
            (_, Some(version)) => t_args(cx, "update-available", &[("version", version)]),
            (_, None) => return None,
        })
    }

    /// Installs the version that was found. `None` while there is nothing to
    /// install.
    fn install_button(&self, id: &'static str, cx: &mut Context<Self>) -> Option<Button> {
        if self.found.is_none() || self.activity == Activity::Installing {
            return None;
        }
        let label = match (self.kind, &self.activity) {
            (InstallKind::Manual, _) => "update-download",
            (_, Activity::InstallFailed(_)) => "update-retry",
            _ => "update-install",
        };
        let install = Button::new(id).primary().label(t(cx, label)).disabled(self.waits(cx));
        Some(install.on_click(cx.listener(|this, _, _, cx| this.install(cx))))
    }

    /// Whether an update cannot be installed because files are deleted.
    fn waits(&self, cx: &App) -> bool {
        self.kind != InstallKind::Manual && self.deletion.read(cx).is_busy()
    }
}

/// The bar at the top of the window, as long as there is something to offer.
impl Render for Updates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = self.message(cx).filter(|_| self.found.is_some() && !self.postponed);
        let Some(message) = message else { return div().into_any_element() };
        let install = self.install_button("update-install", cx);
        let later = install.is_some().then(|| {
            Button::new("update-later")
                .ghost()
                .label(t(cx, "update-later"))
                .on_click(cx.listener(|this, _, _, cx| this.postpone(cx)))
        });
        let theme = cx.theme();
        div()
            .id("update-bar")
            .role(Role::Status)
            .test_support()
            .aria_label(message.clone())
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .bg(theme.info)
            .text_color(theme.info_foreground)
            .child(div().flex_1().min_w_0().child(message))
            .children(later)
            .children(install)
            .into_any_element()
    }
}

/// The version and the search for updates, for the settings.
pub(super) fn render_settings(updates: &Entity<Updates>, cx: &mut App) -> impl IntoElement + use<> {
    let source = cx.try_global::<UpdateSource>();
    let has_source = source.is_some();
    let version = source.map_or(env!("CARGO_PKG_VERSION").to_owned(), |source| source.current_version.to_string());
    let version = t_args(cx, "about-version", &[("version", &version)]);
    updates.update(cx, |this, cx| {
        let status = if has_source { this.message(cx) } else { Some(t(cx, "update-off")) };
        let busy = matches!(this.activity, Activity::Checking | Activity::Installing);
        let check = has_source.then(|| {
            Button::new("update-check")
                .label(t(cx, "update-check"))
                .loading(this.activity == Activity::Checking)
                .disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.check(true, cx)))
        });
        let install = this.install_button("update-install-settings", cx);
        let muted = cx.theme().muted_foreground;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(version)
            .children(status.map(|status| {
                div()
                    .id("update-status")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(status.clone())
                    .text_color(muted)
                    .child(status)
            }))
            .when(has_source, |el| el.child(div().flex().gap_2().children(check).children(install)))
    })
}

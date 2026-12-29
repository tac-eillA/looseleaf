use super::*;
use crate::skin::{self, Tone};
use aero::updates::{self as releases, Release, Verified};

#[derive(Default)]
pub(super) struct Updates {
    release: Option<Release>,
    verified: Option<Verified>,
    scheduled: bool,
    busy: Option<&'static str>,
    error: Option<&'static str>,
}

impl AeroApp {
    fn check_releases(&mut self, cx: &mut Context<Self>) {
        if self.updates.busy.is_some() || self.updates.scheduled || self.updates.verified.is_some()
        {
            return;
        }
        self.updates = Updates {
            busy: Some("Checking GitHub Releases…"),
            ..Default::default()
        };
        cx.spawn(async move |app, cx| {
            let result = cx.background_spawn(async { releases::check() }).await;
            let _ = app.update(cx, |app, cx| {
                app.updates.busy = None;
                match result {
                    Ok(release) => app.updates.release = Some(release),
                    Err(error) => app.updates.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn download_release(&mut self, cx: &mut Context<Self>) {
        if self.updates.busy.is_some() || self.updates.scheduled || self.updates.verified.is_some()
        {
            return;
        }
        let Some(release) = self.updates.release.clone() else {
            return;
        };
        self.updates.busy = Some("Downloading and verifying the update…");
        self.updates.error = None;
        cx.spawn(async move |app, cx| {
            let result = cx.background_spawn(async move { release.download() }).await;
            let _ = app.update(cx, |app, cx| {
                app.updates.busy = None;
                match result {
                    Ok(verified) => app.updates.verified = Some(verified),
                    Err(error) => app.updates.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_updates(&self, cx: &mut Context<Self>) -> AnyElement {
        let panel = || {
            skin::panel()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(10.))
                .p(px(16.))
                .w_full()
        };
        let title = |text: String| {
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text)
        };
        let text = |text: String| {
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .whitespace_normal()
                .child(text)
        };
        let state = &self.updates;
        let mut controls = div().flex().flex_wrap().items_center().gap(px(8.));
        let mut info = panel()
            .child(title(format!("Installed  ·  Aero {}", releases::CURRENT)))
            .child(text("Check the latest stable release from tac-eillA/aero on GitHub. Aero sends no project data, credentials or model settings.".into()));
        if let Some(message) = state.busy.or(state.error) {
            info = info.child(text(message.into()));
        }
        if state.scheduled {
            info = info.child(text("Installation is scheduled. Quit normally to replace ~/.local/bin/aero, then reopen Aero yourself.".into()));
        } else if state.verified.is_some() {
            info = info.child(text("SHA-256 and architecture verified. Install on quit replaces ~/.local/bin/aero after Aero closes. Only the executable changes.".into()));
            controls = controls.child(
                skin::button("install-update", "Install on quit", Tone::Primary)
                    .tab_index(0)
                    .on_click(cx.listener(|app, _, _, cx| {
                        if let Some(verified) = app.updates.verified.take() {
                            verified.schedule();
                            app.updates.scheduled = true;
                            cx.notify();
                        }
                    })),
            );
        }
        if state.scheduled || state.verified.is_some() {
            controls = controls.child(
                skin::button(
                    "discard-update",
                    if state.scheduled {
                        "Cancel installation"
                    } else {
                        "Discard download"
                    },
                    Tone::Secondary,
                )
                .tab_index(0)
                .on_click(cx.listener(|app, _, _, cx| {
                    releases::cancel_install();
                    app.updates.verified = None;
                    app.updates.scheduled = false;
                    cx.notify();
                })),
            );
        } else if state.busy.is_none() {
            controls = controls.child(
                skin::button("check-updates", "Check for updates", Tone::Secondary)
                    .tab_index(0)
                    .on_click(cx.listener(|app, _, _, cx| app.check_releases(cx))),
            );
        }
        let mut body = div().flex().flex_col().gap(px(14.)).w_full();
        if let Some(release) = &state.release {
            if let Some((size, digest)) = release.download_info() {
                info = info.child(text(format!(
                    "Aero {}  ·  {:.1} MiB  ·  Linux {}\nGitHub SHA-256\n{}\n{}",
                    release.version(),
                    size as f64 / 1048576.,
                    std::env::consts::ARCH,
                    &digest[..32],
                    &digest[32..]
                )));
                if state.busy.is_none() && state.verified.is_none() && !state.scheduled {
                    controls = controls.child(
                        skin::button("download-update", "Download and verify", Tone::Primary)
                            .tab_index(0)
                            .on_click(cx.listener(|app, _, _, cx| app.download_release(cx))),
                    );
                }
            } else if release.newer() {
                info = info.child(text("New release available. No matching verified update for this installation. Use your original installation method.".into()));
            } else {
                info = info.child(text("You are up to date.".into()));
            }
        }
        body = body.child(info.child(controls));
        if let Some(release) = &state.release {
            body = body.child(
                panel()
                    .child(title(format!(
                        "Latest stable  ·  Aero {}",
                        release.version()
                    )))
                    .child(text(release.notes().to_string())),
            );
        }
        body = body.child(
            panel()
                .child(title("What’s in this build".into()))
                .child(text(releases::NOTES.trim().into())),
        );
        hub::content_page(
            "updates",
            "Updates",
            "Checks and downloads start only when you choose. In-app installation requires an opted-in Linux desktop copy.",
            body,
        )
    }
}

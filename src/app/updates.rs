use super::*;
use crate::icons::UiIcon;
use crate::skin::{self, Tone};
use chrome::{button, col};
use hub::{caption, section_panel, section_title};
use looseleaf::updates::{self as releases, Release, Verified};
use ui::LooseleafStyled as _;

#[derive(Default)]
pub(super) struct Updates {
    release: Option<Release>,
    verified: Option<Verified>,
    scheduled: bool,
    busy: Option<&'static str>,
    error: Option<&'static str>,
}

impl LooseleafApp {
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
        let state = &self.updates;
        let download = state.release.as_ref().and_then(Release::download_info);
        let mut controls = div().flex().flex_wrap().items_center().gap(px(8.));
        let mut info = section_panel()
            .child(section_title(format!("Installed  ·  Looseleaf {}", releases::CURRENT)))
            .child(caption("Check the latest stable release from tac-eillA/looseleaf on GitHub. Looseleaf sends no project data, credentials or model settings."));
        if let Some(error) = state.error {
            info = info.child(caption(error).text_color(col(d::DANGER)));
        }
        if state.scheduled {
            info = info.child(caption("Installation is scheduled. Quit normally to replace ~/.local/bin/looseleaf, then reopen Looseleaf yourself.").text_color(col(d::SUCCESS)));
        } else if state.verified.is_some() {
            info = info.child(caption("SHA-256 and architecture verified. Install on quit replaces ~/.local/bin/looseleaf after Looseleaf closes. Only the executable changes.").text_color(col(d::SUCCESS)));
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
        } else {
            let idle = state.busy.is_none();
            controls = controls.child(
                button(
                    "check-updates",
                    state.busy.unwrap_or("Check for updates"),
                    Some((UiIcon::Refresh, false)),
                    if download.is_none() {
                        Tone::Primary
                    } else {
                        Tone::Secondary
                    },
                    idle,
                    d::BUTTON_HEIGHT,
                )
                .when(idle, |b| {
                    b.tab_index(0)
                        .on_click(cx.listener(|app, _, _, cx| app.check_releases(cx)))
                }),
            );
        }
        let mut body = div().flex().flex_col().gap(px(d::SPACE_3)).w_full();
        if let Some(release) = &state.release {
            if let Some((size, digest)) = download {
                info = info
                    .child(caption(format!(
                        "Looseleaf {}  ·  {:.1} MiB  ·  Linux {}  ·  GitHub SHA-256",
                        release.version(),
                        size as f64 / 1048576.,
                        std::env::consts::ARCH,
                    )))
                    .child(
                        skin::well().p(px(d::SPACE_2)).child(
                            caption(format!("{}\n{}", &digest[..32], &digest[32..]))
                                .mono(cx)
                                .text_color(col(d::TEXT)),
                        ),
                    );
                if state.busy.is_none() && state.verified.is_none() && !state.scheduled {
                    controls = controls.child(
                        button(
                            "download-update",
                            "Download and verify",
                            Some((UiIcon::Download, false)),
                            Tone::Primary,
                            true,
                            d::BUTTON_HEIGHT,
                        )
                        .tab_index(0)
                        .on_click(cx.listener(|app, _, _, cx| app.download_release(cx))),
                    );
                }
            } else if release.newer() {
                info = info.child(caption("New release available. No matching verified update for this installation. Use your original installation method.").text_color(col(d::WARNING)));
            } else {
                info = info.child(caption("You are up to date.").text_color(col(d::SUCCESS)));
            }
        }
        body = body.child(info.child(controls));
        if let Some(release) = &state.release {
            body = body.child(
                section_panel()
                    .child(section_title(format!(
                        "Latest stable  ·  Looseleaf {}",
                        release.version()
                    )))
                    .child(caption(release.notes().to_string()).w_full()),
            );
        }
        let mut changes = section_panel().child(section_title("What’s in this build"));
        for section in releases::NOTES.trim().split("\n\n") {
            let (title, details) = section.split_once('\n').unwrap_or((section, ""));
            changes = changes.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .gap(px(d::SPACE_1))
                    .border_t_1()
                    .border_color(col(d::LINE_SUBTLE))
                    .pt(px(d::SPACE_3))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .when(!details.is_empty(), |s| s.child(caption(details).w_full())),
            );
        }
        body = body.child(changes);
        hub::content_page(
            "updates",
            "Updates",
            "Checks and downloads start only when you choose. In-app installation requires an opted-in Linux desktop copy.",
            body,
        )
    }
}

//! Local checks shared by first-run setup and Diagnostics. Keep provider
//! discovery, model loading, microphone access and network I/O out of this path.
use super::*;
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Tone};
use chrome::{button, col};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use looseleaf::speech::{SpeechModel, SpeechSettings};
use std::path::Path;

#[derive(Default)]
pub(super) struct Diagnostics {
    pub(super) snapshot: Option<Snapshot>,
    scan: Option<Task<()>>,
    scroll: ScrollHandle,
    copied: bool,
}

pub(super) struct Snapshot {
    pub(super) providers: Vec<(Source, bool)>,
    pub(super) recorder: Option<String>,
    pub(super) speech: Option<SpeechSettings>,
    pub(super) model_present: Option<bool>,
    workspace: Option<bool>,
    storage: Storage,
    active: Option<Source>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Storage {
    Available,
    ReadOnly,
    Unavailable,
}

fn storage_status(path: &Path) -> Storage {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() && meta.permissions().readonly() => Storage::ReadOnly,
        Ok(meta) if meta.is_dir() => Storage::Available,
        _ => Storage::Unavailable,
    }
}

impl Snapshot {
    fn collect(store: Option<&Store>, workspace: Option<&Path>, active: Option<Source>) -> Self {
        let speech = store
            .and_then(|s| s.load_speech_settings().ok())
            .map(|saved| saved.unwrap_or_else(SpeechSettings::initial));
        Self {
            providers: [
                Source::Pi,
                Source::Codex,
                Source::ClaudeCode,
                Source::OpenCode,
            ]
            .into_iter()
            .map(|source| (source, agent::cli_available(source)))
            .collect(),
            recorder: looseleaf::recording::recorder_label(),
            speech,
            model_present: speech.and_then(|s| s.model_present().ok()),
            workspace: workspace.map(Path::is_dir),
            storage: store.map_or(Storage::Unavailable, |s| storage_status(s.root())),
            active,
        }
    }

    fn environment(&self, gpu: Option<&GpuSpecs>) -> Vec<Check> {
        let storage = match self.storage {
            Storage::Available => Check::ok(
                "App data",
                "Found",
                "Looseleaf’s local storage folder is present.",
            ),
            Storage::ReadOnly => Check::warn(
                "App data",
                "Read-only",
                "Check write permissions before saving.",
            ),
            Storage::Unavailable => Check::warn(
                "App data",
                "Unavailable",
                "Check the app data folder and permissions, then restart Looseleaf.",
            ),
        };
        let workspace = match self.workspace {
            Some(true) => Check::ok(
                "Workspace",
                "Open",
                "Looseleaf can locate the current project folder.",
            ),
            Some(false) => Check::warn(
                "Workspace",
                "Missing",
                "Reconnect the drive or choose a different folder.",
            ),
            None => Check::note(
                "Workspace",
                "Local draft",
                "Open a trusted folder to use project chat and builds.",
            ),
        };
        let graphics = match gpu {
            Some(info) if info.is_software_emulated => Check::note(
                "Rendering",
                "Software",
                format!(
                    "{} · Check the graphics driver if panning is slow.",
                    info.device_name
                ),
            ),
            Some(info) => Check::ok(
                "Rendering",
                "Hardware",
                format!("{} · {}", info.device_name, info.driver_name),
            ),
            None => Check::note(
                "Rendering",
                "Active",
                "This platform does not report an adapter name.",
            ),
        };
        vec![storage, workspace, graphics]
    }

    fn agents(&self) -> Vec<Check> {
        let mut checks = vec![match self.active {
            Some(source) => Check::note(
                "Model source",
                source.title(),
                "Use the model picker to check account and model access.",
            ),
            None => Check::note(
                "Model source",
                "Optional",
                "Local workflows run without a coding agent.",
            ),
        }];
        for &(source, found) in &self.providers {
            let (var, detail) = match source {
                Source::Pi | Source::Local => {
                    ("LOOSELEAF_PI_CLI", "Used by Pi and local endpoints.")
                }
                Source::Codex => (
                    "LOOSELEAF_CODEX_CLI",
                    "Requires a ChatGPT login in the Codex CLI.",
                ),
                Source::ClaudeCode => ("LOOSELEAF_CLAUDE_CLI", "Uses your Claude Code CLI login."),
                Source::OpenCode => (
                    "LOOSELEAF_OPENCODE_CLI",
                    "Looseleaf requires OpenCode 2.5.0 or newer.",
                ),
            };
            let name = source.title();
            let selected = self.active.is_some_and(|active| {
                active == source || (active == Source::Local && source == Source::Pi)
            });
            checks.push(if found {
                Check::ok(name, "Found", detail)
            } else if selected {
                Check::warn(
                    name,
                    "Missing",
                    format!("Install {name} or set {var} to its executable."),
                )
            } else {
                Check::note(
                    name,
                    "Not found",
                    format!("Install {name} or set {var} to use this provider."),
                )
            });
        }
        checks
    }

    fn voice(&self) -> Vec<Check> {
        let recorder = match &self.recorder {
            Some(label) => Check::ok(
                "Recorder",
                "Found",
                format!("{label} · Test the microphone in Dictate."),
            ),
            None => Check::note(
                "Recorder",
                "Not found",
                "Install pw-record, parec or arecord, or import a WAV.",
            ),
        };
        let model = match (self.speech, self.model_present) {
            (Some(settings), Some(true)) => {
                let backend = if settings.cpu_only || settings.model == SpeechModel::WhisperCli {
                    "CPU"
                } else {
                    "Automatic device selection"
                };
                Check::ok(
                    settings.model.name(),
                    "Found",
                    format!("{backend} · Dictate checks the model before use."),
                )
            }
            (Some(settings), Some(false)) if settings.model == SpeechModel::WhisperCli => {
                Check::note(
                    "Whisper CLI",
                    "Setup needed",
                    "Check whisper-cli and its GGML model in Dictate.",
                )
            }
            (Some(settings), Some(false)) => Check::note(
                settings.model.name(),
                "Optional",
                format!(
                    "Download {} in Dictate to transcribe locally.",
                    settings.model.size()
                ),
            ),
            (Some(settings), None) => Check::warn(
                settings.model.name(),
                "Check file",
                "Open Dictate to inspect the model or select another one.",
            ),
            (None, _) => Check::warn(
                "Speech settings",
                "Unavailable",
                "Choose a speech model in Dictate to save a new preference.",
            ),
        };
        vec![recorder, model]
    }
}

// The report includes only static labels and status values. A display detail
// can contain a runtime string (e.g. a driver name) and stays in the window.
struct Check {
    label: &'static str,
    status: &'static str,
    detail: String,
    color: u32,
}

impl Check {
    fn ok(label: &'static str, status: &'static str, detail: impl Into<String>) -> Self {
        Self {
            label,
            status,
            detail: detail.into(),
            color: d::SUCCESS,
        }
    }
    fn note(label: &'static str, status: &'static str, detail: impl Into<String>) -> Self {
        Self {
            color: d::TERTIARY,
            ..Self::ok(label, status, detail)
        }
    }
    fn warn(label: &'static str, status: &'static str, detail: impl Into<String>) -> Self {
        Self {
            color: d::WARNING,
            ..Self::ok(label, status, detail)
        }
    }

    fn row(self) -> Div {
        div()
            .w_full()
            .min_w_0()
            .flex_none()
            .flex()
            .items_start()
            .gap(px(12.))
            .px(px(15.))
            .py(px(10.))
            .border_t_1()
            .border_color(col(d::LINE_SUBTLE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(13.))
                            .line_height(px(17.))
                            .child(self.label),
                    )
                    .child(description(self.detail)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(col(self.color))
                    .child(skin::led(self.color))
                    .child(self.status),
            )
    }
}

fn build_info() -> String {
    format!(
        "Looseleaf {} · {} · {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

fn report<'a>(checks: impl IntoIterator<Item = &'a Check>) -> String {
    use std::fmt::Write as _;
    let mut result = format!("{}\nLocal setup checks\n", build_info());
    for check in checks {
        let _ = writeln!(result, "{} — {}", check.label, check.status);
    }
    result
}

fn description(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(col(d::SECONDARY))
        .whitespace_normal()
        .child(text.into())
}

fn section(
    id: &'static str,
    icon_id: UiIcon,
    title: &'static str,
    action: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    checks: Vec<Check>,
) -> Div {
    skin::panel()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .flex_wrap()
                .pl(px(15.))
                .pr(px(10.))
                .py(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon(icon_id, 16., col(d::SECONDARY)))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        ),
                )
                .child(
                    button(
                        id,
                        action,
                        Some((UiIcon::ChevronRight, true)),
                        Tone::Quiet,
                        true,
                        28.,
                    )
                    .tab_index(0)
                    .on_click(on_click),
                ),
        )
        .children(checks.into_iter().map(Check::row))
}

impl LooseleafApp {
    pub(super) fn refresh_diagnostics(&mut self, cx: &mut Context<Self>) {
        let workspace = self.workspace.active().map(|w| w.path.clone());
        let active = (!self.models.model.id.trim().is_empty()).then_some(self.models.model.source);
        let store = self.store.clone();
        self.diagnostics.snapshot = None;
        self.diagnostics.copied = false;
        // Replacing the GPUI task cancels the previous completion. A late
        // check cannot overwrite the new workspace's status.
        self.diagnostics.scan = Some(cx.spawn(async move |app, cx| {
            let result = cx
                .background_spawn(async move {
                    Snapshot::collect(store.as_ref(), workspace.as_deref(), active)
                })
                .await;
            let _ = app.update(cx, |app, cx| {
                app.diagnostics.snapshot = Some(result);
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn render_diagnostics(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.diagnostics.snapshot.as_ref();
        let ready = current.is_some();
        let copied = self.diagnostics.copied;
        let compact = window.viewport_size().width < px(650.);
        let refresh = button(
            "checks-refresh",
            if ready { "Refresh" } else { "Checking…" },
            Some((UiIcon::Refresh, false)),
            Tone::Secondary,
            ready,
            32.,
        )
        .when(ready, |b| {
            b.tab_index(0)
                .on_click(cx.listener(|app, _, _, cx| app.refresh_diagnostics(cx)))
        });
        let copy = button(
            "checks-copy",
            if copied { "Copied" } else { "Copy report" },
            Some((if copied { UiIcon::Check } else { UiIcon::Copy }, false)),
            Tone::Primary,
            ready,
            32.,
        )
        .when(ready, |b| {
            b.tab_index(0).on_click(cx.listener(|app, _, window, cx| {
                if let Some(current) = &app.diagnostics.snapshot {
                    let checks = [
                        current.environment(window.gpu_specs().as_ref()),
                        current.agents(),
                        current.voice(),
                    ];
                    cx.write_to_clipboard(ClipboardItem::new_string(report(
                        checks.iter().flatten(),
                    )));
                    app.diagnostics.copied = true;
                    cx.notify();
                }
            }))
        });
        let heading = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(22.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Diagnostics"),
            )
            .child(description(build_info()).whitespace_nowrap());
        let tools = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                skin::button("diagnostic-log", "Agent log", Tone::Secondary)
                    .tab_index(0)
                    .on_click(cx.listener(|app, _, w, cx| app.open_hub(Hub::Supervision, w, cx))),
            )
            .child(refresh)
            .child(copy);
        let notice = "These local checks don’t run agents, contact servers or access the microphone. The report excludes paths, credentials and project content.";
        let mut content = div()
            .w_full()
            .max_w(px(820.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(14.))
            .pt(px(if compact { 16. } else { 28. }))
            .pb(px(30.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(heading)
                    .child(tools),
            )
            .child(description(notice));
        if let Some(data) = current {
            content = content
                .child(section(
                    "checks-workspace",
                    UiIcon::Folder,
                    "On this device",
                    "Open folder",
                    cx.listener(|app, _, window, cx| {
                        app.run_hub_action(HubAction::Workspace, window, cx)
                    }),
                    data.environment(window.gpu_specs().as_ref()),
                ))
                .child(section(
                    "checks-agents",
                    UiIcon::Model,
                    "Coding agents",
                    "Models",
                    cx.listener(|app, _, window, cx| {
                        app.run_hub_action(HubAction::Models, window, cx)
                    }),
                    data.agents(),
                ))
                .child(section(
                    "checks-speech",
                    UiIcon::Mic,
                    "Local speech",
                    "Dictate",
                    cx.listener(|app, _, window, cx| {
                        app.run_hub_action(HubAction::Dictate, window, cx)
                    }),
                    data.voice(),
                ));
        } else {
            content = content.child(description("Checking local files and installed tools…"));
        }
        div()
            .relative()
            .size_full()
            .min_h_0()
            .tab_group()
            .child(
                div()
                    .id("diagnostics-scroll")
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .px(px(if compact { 16. } else { 32. }))
                    .overflow_y_scroll()
                    .track_scroll(&self.diagnostics.scroll)
                    .child(content),
            )
            .child(
                Scrollbar::vertical(&self.diagnostics.scroll)
                    .scrollbar_show(ScrollbarShow::Scrolling),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GpuSpecs, Snapshot, Source, SpeechModel, SpeechSettings, Storage, d, report, storage_status,
    };

    fn fixture() -> Snapshot {
        Snapshot {
            providers: vec![(Source::Pi, false), (Source::Codex, true)],
            recorder: Some("private /user/name".into()),
            speech: Some(SpeechSettings {
                model: SpeechModel::Parakeet,
                cpu_only: false,
            }),
            model_present: Some(false),
            workspace: None,
            storage: Storage::Available,
            active: None,
        }
    }

    #[test]
    fn report_keeps_only_build_identity_and_fixed_statuses() {
        let data = fixture();
        let gpu = GpuSpecs {
            is_software_emulated: false,
            device_name: "private device".into(),
            driver_name: "private driver".into(),
            driver_info: "private metadata".into(),
        };
        let checks = [data.environment(Some(&gpu)), data.agents(), data.voice()];
        let text = report(checks.iter().flatten());
        assert!(text.contains("Rendering — Hardware"));
        assert!(text.contains("Codex — Found"));
        assert!(text.contains("Recorder — Found"));
        assert!(!text.contains("private"));
        assert!(!text.contains('/'));
    }

    #[test]
    fn unconfigured_optional_features_do_not_flag_fresh_installs() {
        let mut data = fixture();
        assert!(data.agents().iter().all(|c| c.color != d::WARNING));
        assert!(data.voice().iter().all(|c| c.color != d::WARNING));
        data.active = Some(Source::Local);
        assert_eq!(data.agents()[1].color, d::WARNING);
        data.model_present = None;
        assert_eq!(data.voice()[1].color, d::WARNING);
    }

    #[test]
    fn missing_storage_is_reported_without_recreating_it() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");
        assert_eq!(storage_status(&missing), Storage::Unavailable);
        assert!(!missing.exists());
        assert_eq!(storage_status(root.path()), Storage::Available);
    }
}

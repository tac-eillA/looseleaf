//! First launch and the replayable setup tour. Never infer "new user" from
//! absent credentials. Offline users may have nothing but a private draft.
use super::*;
use crate::disk;
use crate::icons::{UiIcon, icon};
use crate::skin::{self, Appearance, Tone};
use anyhow::{Result, ensure};
use chrome::{button, col, with_focus};
use serde::{Deserialize, Serialize};
use std::io::Read as _;
use ui::LooseleafStyled as _;

const FILE: &str = "setup.json";
const MAX_BYTES: u64 = 4096;

#[derive(Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    complete: bool,
    start_home: bool,
}

impl Preferences {
    fn load(store: &Store) -> Result<Self> {
        let path = store.root().join(FILE);
        let Some(file) = disk::open_private_file_if_exists(&path)? else {
            // A store from an earlier release may only have a model, memory,
            // or an unfamiliar file. Only an empty store starts the tour.
            let occupied = std::fs::read_dir(store.root())?
                .next()
                .transpose()?
                .is_some();
            return Ok(Self {
                complete: occupied,
                start_home: false,
            });
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= MAX_BYTES as usize,
            "setup.json exceeds 4 KiB"
        );
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn save(&self, store: &Store) -> Result<()> {
        // Refuse to replace unknown, malformed, or linked preferences.
        Self::load(store)?;
        disk::atomic_write(&store.root().join(FILE), &serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Setup {
    prefs: Preferences,
    page: usize,
    focus: Vec<FocusHandle>,
}

const PAGES: [(&str, &str); 4] = [
    (
        "Welcome to Looseleaf",
        "Sketch an idea, plan a project or work with an agent on one canvas. You can start offline without an account.",
    ),
    (
        "What stays on your device",
        "Decide when to use an agent and what it can change.",
    ),
    (
        "Connect your tools",
        "Finish setup and open a tool, or continue to the examples. You can also configure these later in Settings.",
    ),
    (
        "Choose a starting point",
        "Use your current canvas or add an example. You decide when to run it.",
    ),
];

impl LooseleafApp {
    /// The window already installed the stored theme via skin::install_appearance.
    /// Keep that single source of truth when replaying this wizard.
    pub(super) fn load_setup(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        match Preferences::load(store) {
            Ok(prefs) => {
                self.setup.prefs = prefs;
                self.setup.page = 0;
                if !self.setup.prefs.complete {
                    // Discovery and changing appearance may write their own
                    // files before the user has finished the tour.
                    self.save_setup_prefs(cx);
                    return true;
                }
            }
            Err(err) => self.error(format!("Could not read startup preferences. {err}"), cx),
        }
        false
    }

    fn save_setup_prefs(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = &self.store
            && let Err(err) = self.setup.prefs.save(store)
        {
            self.error(format!("Could not save startup preferences. {err}"), cx);
        }
        cx.notify();
    }

    pub(super) fn start_home(&self) -> bool {
        self.setup.prefs.start_home
    }

    pub(super) fn set_start_home(&mut self, value: bool, cx: &mut Context<Self>) {
        self.setup.prefs.start_home = value;
        self.save_setup_prefs(cx);
    }

    pub(super) fn finish_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup.page = 0;
        self.setup.prefs.complete = true;
        self.save_setup_prefs(cx);
        self.close_hub(window, cx);
    }

    fn setup_preferences(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let mut appearance = div().flex().gap(px(5.));
        for (i, (mode, label)) in [
            (Appearance::System, "System"),
            (Appearance::Light, "Light"),
            (Appearance::Dark, "Dark"),
        ]
        .into_iter()
        .enumerate()
        {
            let option = skin::button(
                ("setup-theme", i),
                label,
                choice(skin::appearance() == mode),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Err(error) = skin::set_appearance(mode, window, cx) {
                    this.error(format!("Could not save appearance. {error}"), cx);
                }
            }));
            appearance = appearance.child(with_focus(option, &self.setup.focus[i]));
        }
        let mut startup = div().flex().gap(px(5.));
        for (i, (value, label)) in [(false, "Canvas"), (true, "Home")].into_iter().enumerate() {
            let option = skin::button(
                ("setup-start", i),
                label,
                choice(self.start_home() == value),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.set_start_home(value, cx)));
            startup = startup.child(with_focus(option, &self.setup.focus[3 + i]));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(if compact { 8. } else { 18. }))
            .when(!compact, |body| body.child(workflow_example(cx)))
            .child(setting("Appearance", appearance))
            .child(setting("Open on launch", startup))
    }

    fn setup_tools(&self, cx: &mut Context<Self>) -> Div {
        let report = self.diagnostics.snapshot.as_ref();
        let providers = report.map(|r| {
            r.providers
                .iter()
                .filter(|(_, found)| *found)
                .map(|(source, _)| source.title())
                .collect::<Vec<_>>()
                .join(", ")
        });
        let agent = match providers.as_deref() {
            Some("") => "No agent CLI detected. You can still run local functions.".to_owned(),
            Some(names) => format!("Found {names}. Choose a signed-in provider and model."),
            None => "Checking for Pi, Codex, Claude Code and OpenCode…".to_owned(),
        };
        let voice = match report {
            Some(r) if r.recorder.is_none() => {
                "No recorder found. You can import WAV files or type.".to_owned()
            }
            Some(r) => match (r.speech, r.model_present) {
                (Some(settings), Some(true)) => format!(
                    "{} installed. Test your microphone in Dictate.",
                    settings.model.name()
                ),
                _ => "Choose Parakeet or Whisper in Dictate. Downloads are optional.".to_owned(),
            },
            None => "Checking local recording and speech models…".to_owned(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(self.setup_link(
                0,
                UiIcon::Folder,
                "Workspace",
                "Open a trusted folder for project chats and builds.",
                HubAction::Workspace,
                cx,
            ))
            .child(self.setup_link(
                1,
                UiIcon::Model,
                "Coding agent",
                &agent,
                HubAction::Models,
                cx,
            ))
            .child(self.setup_link(
                2,
                UiIcon::Mic,
                "Local dictation",
                &voice,
                HubAction::Dictate,
                cx,
            ))
    }

    fn setup_link(
        &self,
        index: usize,
        glyph: UiIcon,
        title: &'static str,
        description: &str,
        action: HubAction,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = skin::panel()
            .id(("setup-link", index))
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(col(d::HOVER)).border_color(col(d::LINE)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(info_row(glyph, title, description)),
            )
            .child(icon(UiIcon::ArrowRight, 16., col(d::SECONDARY)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.finish_setup(window, cx);
                this.run_hub_action(action, window, cx);
            }));
        with_focus(row, &self.setup.focus[index])
    }

    pub(super) fn render_setup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Five choices on the first page, plus persistent Back and Continue.
        if self.setup.focus.is_empty() {
            self.setup.focus = (0..7).map(|_| cx.focus_handle().tab_stop(true)).collect();
        }
        let page = self.setup.page;
        let compact = window.viewport_size().height < px(600.);
        let (title, text) = PAGES[page];
        let contents = match page {
            0 => self.setup_preferences(compact, cx),
            1 => div().flex().flex_col().gap(px(if compact {10.} else {20.}))
                .child(info_row(UiIcon::Lock, "Local work", "Canvas edits, Lua functions and speech recognition run here. Model downloads and public feeds use the network."))
                .child(info_row(UiIcon::Send, "Sending content", "Chat sends context to your model. Double-tapping a capture sends the crop. Generate graph sends your reviewed transcript."))
                .child(info_row(UiIcon::Code, "Workspace access", "Ask can read project files. Each Build needs approval to edit files and run commands. Stopping cannot undo changes.")),
            2 => self.setup_tools(cx),
            _ => div().flex().flex_col().gap(px(8.))
                .when(!self.setup.prefs.complete && self.workspace.active().is_none() && self.document.pristine() && *self.editor.read(cx).graph() == Graph::starter(), |body| {
                    body.child(self.setup_link(2, UiIcon::FilePlus, "Start blank", "Create an empty canvas for your first workflow.", HubAction::NewGraph, cx))
                })
                .child(self.setup_link(0, UiIcon::Code, "Add Clamp value", "Run offline. Change the input from 15 to 7 and compare the results.", HubAction::Clamp, cx))
                .child(self.setup_link(1, UiIcon::Graph, "Add Daily reading plan", "Fetch & run loads public news and papers for an hour of reading.", HubAction::Reading, cx)),
        };
        let next = page + 1 < PAGES.len();
        let continue_button = button(
            "setup-next",
            if next { "Continue" } else { "Open canvas" },
            Some((UiIcon::ArrowRight, true)),
            Tone::Primary,
            true,
            34.,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if next {
                this.setup.page = page + 1;
                if this.setup.page == 2 {
                    this.refresh_diagnostics(cx);
                }
                cx.notify();
            } else {
                this.finish_setup(window, cx);
                this.run_hub_action(HubAction::Graph, window, cx);
            }
        }));
        let controls = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .when(page > 0, |row| {
                let back = button(
                    "setup-back",
                    "Back",
                    Some((UiIcon::ArrowLeft, false)),
                    Tone::Quiet,
                    true,
                    34.,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.setup.page = page - 1;
                    if page == 1 {
                        this.setup.focus[6].focus(window);
                    }
                    cx.notify();
                }));
                row.child(with_focus(back, &self.setup.focus[5]))
            })
            .child(with_focus(continue_button, &self.setup.focus[6]));
        let footer = div()
            .w_full()
            .max_w(px(600.))
            .flex_none()
            .flex()
            .justify_between()
            .items_center()
            .child(progress(page, cx))
            .child(controls);
        let content = div()
            .w_full()
            .max_w(px(600.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(if compact { 12. } else { 26. }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(if compact { 21. } else { 30. }))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(if compact { 13. } else { 15. }))
                            .line_height(px(if compact { 18. } else { 22. }))
                            .text_color(col(d::SECONDARY))
                            .child(text),
                    ),
            )
            .child(contents);
        skin::shell()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .min_h(px(0.))
            .px(px(20.))
            .pb(px(if compact { 10. } else { 30. }))
            .child(
                div()
                    .id(("setup-page", page))
                    .overflow_y_scroll()
                    .w_full()
                    .min_h(px(0.))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .py(px(if compact { 12. } else { 24. }))
                    .px(px(4.))
                    .child(div().flex_1())
                    .child(content)
                    .child(div().flex_1()),
            )
            .child(footer)
            .into_any_element()
    }
}

fn choice(active: bool) -> Tone {
    if active {
        Tone::Selected
    } else {
        Tone::Secondary
    }
}

fn setting(label: &'static str, buttons: Div) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .child(buttons)
}

fn info_row(glyph: UiIcon, title: &'static str, text: &str) -> Div {
    div()
        .w_full()
        .flex_none()
        .min_w(px(0.))
        .flex()
        .items_start()
        .gap(px(12.))
        .child(div().pt(px(2.)).child(icon(glyph, 17., col(d::SECONDARY))))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(17.))
                        .text_color(col(d::SECONDARY))
                        .whitespace_normal()
                        .child(text.to_owned()),
                ),
        )
}

fn progress(page: usize, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .children((0..PAGES.len()).map(|i| {
            div()
                .w(px(22.))
                .h(px(4.))
                .rounded_full()
                .bg(col(if i <= page { d::ACCENT } else { d::LINE }))
        }))
        .child(
            div()
                .ml(px(6.))
                .mono(cx)
                .text_size(px(11.))
                .text_color(col(d::TERTIARY))
                .child(format!("{} / {}", page + 1, PAGES.len())),
        )
}

/// Miniature of the bundled offline example, using the editor's pin colors.
fn workflow_example(cx: &App) -> Div {
    let value = |label: &'static str, tone, bg| {
        div()
            .px(px(13.))
            .py(px(7.))
            .rounded(px(7.))
            .mono(cx)
            .font_weight(FontWeight::MEDIUM)
            .bg(col(bg))
            .text_color(col(tone))
            .child(label)
    };
    let wire = || {
        div()
            .flex_1()
            .flex()
            .items_center()
            .child(skin::led(d::LINE_STRONG))
            .child(div().h(px(1.)).flex_1().bg(col(d::LINE_STRONG)))
            .child(icon(UiIcon::ChevronRight, 13., col(d::LINE_STRONG)))
    };
    skin::well()
        .flex()
        .items_center()
        .px(px(24.))
        .py(px(26.))
        .bg(col(d::GRAPH))
        .border_color(col(d::LINE_SUBTLE))
        .child(value("15", d::FUNCTION, d::FUNCTION_SOFT))
        .child(wire())
        .child(
            skin::panel()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(16.))
                .py(px(12.))
                .child(icon(UiIcon::Code, 19., col(d::FUNCTION)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("Clamp value"))
                        .child(
                            div()
                                .mono(cx)
                                .text_size(px(11.))
                                .text_color(col(d::TERTIARY))
                                .child("range 1–10"),
                        ),
                ),
        )
        .child(wire())
        .child(value("10", d::SUCCESS, d::SUCCESS_SOFT))
}

#[cfg(test)]
mod tests {
    use super::{Appearance, FILE, MAX_BYTES, Preferences, Settings, Store};

    #[test]
    fn only_an_empty_profile_is_new() {
        for name in [
            "draft-graph.json",
            "settings.json",
            "recent-workspaces.json",
            "speech.json",
            "appearance.json",
            "functions.json",
            "workspaces",
            "unknown.bin",
        ] {
            let root = tempfile::tempdir().unwrap();
            let store = Store::open_at(root.path()).unwrap();
            assert_eq!(Preferences::load(&store).unwrap(), Preferences::default());
            if name == "workspaces" {
                std::fs::create_dir(root.path().join(name)).unwrap();
            } else {
                std::fs::write(root.path().join(name), b"existing data").unwrap();
            }
            let prefs = Preferences::load(&store).unwrap();
            assert!(prefs.complete, "unexpected first launch with {name}");
            assert!(!prefs.start_home);
            assert!(!root.path().join(FILE).exists());
        }
    }

    #[test]
    fn interrupted_setup_resumes_and_finishing_preserves_other_preferences() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open_at(root.path()).unwrap();
        let mut prefs = Preferences {
            complete: false,
            start_home: true,
        };
        prefs.save(&store).unwrap();
        store.save_appearance(Appearance::Dark).unwrap();
        store.save_settings(&Settings::default()).unwrap();
        let existing = std::fs::read(root.path().join("settings.json")).unwrap();
        assert_eq!(Preferences::load(&store).unwrap(), prefs);
        prefs.complete = true;
        prefs.save(&store).unwrap();
        let reopened = Store::open_at(root.path()).unwrap();
        assert_eq!(Preferences::load(&reopened).unwrap(), prefs);
        assert_eq!(reopened.load_appearance().unwrap(), Appearance::Dark);
        assert_eq!(
            std::fs::read(root.path().join("settings.json")).unwrap(),
            existing
        );
    }

    #[test]
    fn unreadable_or_newer_setup_data_is_preserved() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open_at(root.path()).unwrap();
        let path = root.path().join(FILE);
        let oversized = vec![b' '; MAX_BYTES as usize + 1];
        for bytes in [
            b"broken".as_slice(),
            br#"{"complete":true,"start_home":false,"new_field":1}"#,
            &oversized,
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(Preferences::load(&store).is_err());
            assert!(Preferences::default().save(&store).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
    }

    #[cfg(unix)]
    #[test]
    fn linked_setup_is_never_followed_or_replaced() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open_at(root.path()).unwrap();
        let path = root.path().join(FILE);
        let original = root.path().join("existing");
        std::fs::write(&original, b"private").unwrap();
        std::os::unix::fs::symlink(&original, &path).unwrap();
        assert!(Preferences::load(&store).is_err());
        assert!(Preferences::default().save(&store).is_err());
        assert!(path.is_symlink());
        assert_eq!(std::fs::read(&original).unwrap(), b"private");
    }
}

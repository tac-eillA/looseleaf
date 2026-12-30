//! Reviewed destinations and local audio controls. A transcription never
//! requests a destination on its own, even if it is a recognized command.
use super::*;
use crate::graph::{NodeEdit, NodeId};
use looseleaf::speech::VoicePreferences;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Canvas,
    Fit,
    Chat,
    Show(NodeId),
}

pub(super) fn navigate(text: &str, graph: &Graph, selected: Option<NodeId>) -> Option<Destination> {
    let text = text
        .trim()
        .trim_end_matches(['.', '?', '!'])
        .trim()
        .to_lowercase();
    match text.as_str() {
        "canvas" | "open canvas" => Some(Destination::Canvas),
        "fit canvas" => Some(Destination::Fit),
        "chat" | "open chat" => Some(Destination::Chat),
        "next node" | "previous node" => {
            let nodes = graph.nodes();
            if nodes.is_empty() {
                return None;
            }
            let index = nodes.iter().position(|node| Some(node.id) == selected);
            let next = if text == "next node" {
                index.map_or(0, |i| (i + 1) % nodes.len())
            } else {
                (index.unwrap_or(0) + nodes.len() - 1) % nodes.len()
            };
            Some(Destination::Show(nodes[next].id))
        }
        _ => {
            let title = text.strip_prefix("show ")?;
            let mut matches = graph
                .nodes()
                .iter()
                .filter(|node| node.title.trim().to_lowercase() == title);
            let node = matches.next()?;
            matches
                .next()
                .is_none()
                .then_some(Destination::Show(node.id))
        }
    }
}

pub(crate) fn append_text(existing: &str, text: &str) -> String {
    let separator = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    format!("{existing}{separator}{}", text.trim())
}

fn append_note(graph: &Graph, id: NodeId, text: &str) -> anyhow::Result<Graph> {
    let node = graph
        .node(id)
        .ok_or_else(|| anyhow!("The selected node is unavailable."))?;
    let mut next = graph.clone();
    next.edit_node(
        id,
        NodeEdit {
            body: Some(append_text(&node.body, text)),
            ..Default::default()
        },
    )?;
    Ok(next)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VoiceJob {
    Load,
    Save,
    Read,
    Remove,
}

pub(super) struct VoiceTools {
    pub open: bool,
    pub target: Option<NodeId>,
    pub chat: bool,
    pub input: Entity<InputState>,
    pub vocabulary: Entity<InputState>,
    pub suppress_noise: bool,
    pub stop_on_silence: bool,
    pub held: bool,
    pub confirm: Option<SpeechModel>,
    pub status: String,
    pub pending: Option<VoiceJob>,
    job: Option<JobSlot<anyhow::Result<Option<VoicePreferences>>>>,
    last_sound: Option<Duration>,
}

impl VoiceTools {
    pub fn new(window: &mut Window, cx: &mut Context<Dictate>) -> Self {
        Self {
            open: false,
            target: None,
            chat: false,
            input: cx.new(|cx| InputState::new(window, cx).placeholder("System default")),
            vocabulary: cx.new(|cx| {
                InputState::new(window, cx)
                    .auto_grow(3, 3)
                    .placeholder("loose leaf = Looseleaf\nloo ah = Lua")
            }),
            suppress_noise: false,
            stop_on_silence: false,
            held: false,
            confirm: None,
            status: String::new(),
            pending: None,
            job: None,
            last_sound: None,
        }
    }

    pub fn options(&self, cx: &App) -> VoicePreferences {
        VoicePreferences {
            input: self.input.read(cx).value().trim().into(),
            vocabulary: self.vocabulary.read(cx).value().to_string(),
            suppress_noise: self.suppress_noise,
            stop_on_silence: self.stop_on_silence,
        }
    }

    pub fn cancel(&mut self) {
        if let Some(job) = &self.job {
            job.cancel();
        }
    }

    pub fn reset_take(&mut self) {
        self.last_sound = None;
        self.held = false;
    }

    pub fn silence(&mut self, level: f32, elapsed: Duration) -> bool {
        self.stop_on_silence && trailing_silence(&mut self.last_sound, level, elapsed)
    }
}

// Don't cut off a speaker before they start. Use the raw meter, not its UI animation.
fn trailing_silence(last: &mut Option<Duration>, level: f32, elapsed: Duration) -> bool {
    if level >= 0.018 {
        *last = Some(elapsed);
    }
    last.is_some_and(|time| elapsed.saturating_sub(time) >= Duration::from_secs(2))
}

pub(super) enum Route {
    Chat,
    Node,
    Navigate,
}

impl Dictate {
    pub fn set_destinations(&mut self, node: Option<NodeId>, chat: bool) {
        self.voice.target = node;
        self.voice.chat = chat;
    }

    pub(super) fn start_voice_job(
        &mut self,
        kind: VoiceJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.voice.pending.is_some() || !self.can_capture() {
            return;
        }
        if kind == VoiceJob::Remove {
            if self.status_job.is_some() || self.provision_job.is_some() {
                return;
            }
            if self.voice.confirm != Some(self.settings.model) {
                self.voice.confirm = Some(self.settings.model);
                cx.notify();
                return;
            }
        }
        self.voice.confirm = None;
        let options = self.voice.options(cx);
        let store = self.store.clone();
        let settings = self.settings;
        let text = (kind == VoiceJob::Read).then(|| self.transcript(cx));
        let job = jobs::spawn_job("looseleaf-voice", move |cancel| {
            match kind {
                VoiceJob::Load => {
                    return store
                        .as_ref()
                        .map(Store::load_voice_preferences)
                        .transpose();
                }
                VoiceJob::Save => {
                    let store = store.ok_or_else(|| {
                        anyhow!("No local store. Options apply to this panel only.")
                    })?;
                    store.save_voice_preferences(&options)?;
                }
                VoiceJob::Read => {
                    looseleaf::speech::speak(text.as_deref().unwrap_or_default(), &cancel)?
                }
                VoiceJob::Remove => settings.remove_download(&cancel)?,
            }
            Ok(None)
        });
        match job {
            Ok(job) => {
                self.voice.job = Some(job);
                self.voice.pending = Some(kind);
                self.voice.status = match kind {
                    VoiceJob::Load => "Loading preferences…",
                    VoiceJob::Save => "Saving preferences…",
                    VoiceJob::Read => "Reading aloud…",
                    VoiceJob::Remove => "Verifying the downloaded copy before removal…",
                }
                .into();
                self.ensure_ticker(window, cx);
            }
            Err(_) => self.voice.status = "Could not start the voice worker.".into(),
        }
        cx.notify();
    }

    pub(super) fn poll_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(job) = &self.voice.job else {
            return false;
        };
        let outcome = match job.rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(anyhow!("Voice worker stopped.")),
            Ok(outcome) => outcome,
        };
        self.voice.job = None;
        let kind = self.voice.pending.take();
        self.voice.status = match outcome {
            Err(error) => error.to_string(),
            Ok(Some(options)) => {
                self.voice
                    .input
                    .update(cx, |input, cx| input.set_value(options.input, window, cx));
                self.voice.vocabulary.update(cx, |input, cx| {
                    input.set_value(options.vocabulary, window, cx)
                });
                self.voice.suppress_noise = options.suppress_noise;
                self.voice.stop_on_silence = options.stop_on_silence;
                String::new()
            }
            Ok(None) => match kind {
                Some(VoiceJob::Remove) => {
                    self.auto_transcribe = false;
                    self.speech_error = None;
                    self.start_status_check(window, cx);
                    "Downloaded model removed.".into()
                }
                Some(VoiceJob::Save) => "Saved on this device.".into(),
                _ => String::new(),
            },
        };
        true
    }

    pub(super) fn route_transcript(&mut self, route: Route, cx: &mut Context<Self>) {
        if !self.can_capture() {
            return;
        }
        let text = self.transcript(cx);
        if text.trim().is_empty() {
            return;
        }
        let event = match route {
            Route::Chat if self.voice.chat => DictateEvent::Draft(text),
            Route::Node => {
                let Some(id) = self.voice.target else {
                    return;
                };
                match append_note(&self.existing, id, &text) {
                    Ok(graph) => DictateEvent::Apply(graph),
                    Err(err) => {
                        self.voice.status = err.to_string();
                        cx.notify();
                        return;
                    }
                }
            }
            Route::Navigate => {
                let Some(destination) = navigate(&text, &self.existing, self.voice.target) else {
                    return;
                };
                DictateEvent::Navigate(destination)
            }
            _ => return,
        };
        self.applied = true;
        self.shutdown_work();
        cx.emit(event);
        cx.notify();
    }

    pub(super) fn release_talk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.voice.held) {
            return;
        }
        match self.stage {
            Stage::StartingMic => {
                self.cancel_active(window, cx);
            }
            Stage::Recording => self.stop_recording(window, cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::NodeKind;

    #[test]
    fn navigation_requires_an_exact_safe_command_and_unique_target() {
        let mut graph = Graph::new();
        assert_eq!(navigate("next node", &graph, None), None);
        let a = graph
            .add_node(NodeKind::Note, "First", "one", 0., 0.)
            .unwrap();
        let b = graph
            .add_node(NodeKind::Note, "Second", "two", 10., 0.)
            .unwrap();
        assert_eq!(
            navigate(" SHOW First. ", &graph, None),
            Some(Destination::Show(a))
        );
        assert_eq!(
            navigate("previous node", &graph, Some(a)),
            Some(Destination::Show(b))
        );
        assert_eq!(
            navigate("Next node!", &graph, Some(b)),
            Some(Destination::Show(a))
        );
        assert_eq!(
            navigate("Open Chat.", &graph, None),
            Some(Destination::Chat)
        );
        assert_eq!(navigate("fit canvas", &graph, None), Some(Destination::Fit));
        graph
            .add_node(NodeKind::Function, "first", "three", 20., 0.)
            .unwrap();
        for blocked in [
            "show first",
            "start build",
            "send chat",
            "run",
            "open chat and send",
            "approve",
            "show second then run",
        ] {
            assert_eq!(navigate(blocked, &graph, None), None);
        }
    }

    #[test]
    fn appending_preserves_drafts_and_all_other_node_fields() {
        let graph = Graph::starter();
        let id = graph.nodes()[0].id;
        let note = append_note(&graph, id, "  another line ").unwrap();
        let mut expected = graph.clone();
        let body = format!("{}\nanother line", graph.nodes()[0].body);
        expected
            .edit_node(
                id,
                NodeEdit {
                    body: Some(body),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(note, expected);
        assert!(append_note(&graph, id, &"x".repeat(2_000_000)).is_err());
        assert_eq!(append_text("existing  \n", "hello"), "existing  \nhello");
        assert_eq!(append_text("", " hello "), "hello");
    }

    #[test]
    fn silence_requires_audible_input_then_two_quiet_seconds() {
        let mut last = None;
        for (ms, level, stop) in [
            (3000, 0., false),
            (4000, 0.4, false),
            (5900, 0.001, false),
            (5950, 0.1, false),
            (7949, 0., false),
            (7950, 0., true),
        ] {
            assert_eq!(
                trailing_silence(&mut last, level, Duration::from_millis(ms)),
                stop
            );
        }
    }
}

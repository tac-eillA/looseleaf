//! Conversation jobs have independent identities. A completed reply may still
//! be writing while the live stream is gone. Loaded history stays workspace-bound.
use super::*;
use crate::lifecycle::Lifecycle;
use crate::store::{Conversation, ConversationSummary};

#[derive(Default)]
pub(super) struct AgentSession {
    pub run: Option<ActiveRun>,
    pub convs: Vec<ConversationSummary>,
    pub active_conv: Option<ConversationId>,
    pub conversation: Option<Conversation>,
    /// Entries that finished but could not be persisted yet. They stay visible
    /// and are retried before anything else touches the conversation.
    pub pending_entries: Vec<TranscriptEntry>,
    pub pending_conv: Option<ConversationId>,
}

/// Window-wide sequences must survive A → B → A workspace replacement.
#[derive(Default)]
pub(super) struct ConversationJobs {
    chat_write_seq: u64,
    pub chat_write: Option<ChatWriteFlight>,
    chat_nav_seq: u64,
    pub chat_nav_pending: Option<ChatNavPending>,
    pub composer_drafts: HashMap<PathBuf, String>,
}

pub(super) struct Turn {
    pub request: agent::Request,
    pub conversation: ConversationId,
    pub user_entry: TranscriptEntry,
    pub mode: ComposerMode,
    pub graph_build: bool,
    pub action: Option<ActionRunMeta>,
}

impl ConversationJobs {
    pub fn invalidate_chat_navigation(&mut self) {
        self.chat_nav_seq = self.chat_nav_seq.wrapping_add(1);
        self.chat_nav_pending = None;
    }

    pub fn begin_chat_navigation(
        &mut self,
        workspace: &std::path::Path,
        kind: ChatNavKind,
    ) -> (u64, ChatNavOutcomeCell) {
        self.chat_nav_seq = self.chat_nav_seq.wrapping_add(1);
        let seq = self.chat_nav_seq;
        let outcome: ChatNavOutcomeCell = Arc::new((Mutex::new(None), Condvar::new()));
        self.chat_nav_pending = Some(ChatNavPending {
            seq,
            workspace: workspace.to_path_buf(),
            kind,
            outcome: outcome.clone(),
        });
        (seq, outcome)
    }

    pub fn begin_write(
        &mut self,
        ws_path: PathBuf,
        conversation: ConversationId,
        outcome: AppendOutcomeCell,
    ) -> u64 {
        debug_assert!(self.chat_write.is_none());
        self.chat_write_seq = self.chat_write_seq.wrapping_add(1);
        let token = self.chat_write_seq;
        self.chat_write = Some(ChatWriteFlight {
            token,
            workspace: ws_path,
            conversation,
            outcome,
        });
        token
    }
}

impl AgentSession {
    /// Entries of the active conversation plus any not-yet-persisted tail.
    pub fn pending_for_active(&self) -> &[TranscriptEntry] {
        if self.pending_conv == self.active_conv {
            &self.pending_entries
        } else {
            &[]
        }
    }

    /// Keep `combined` as the visible retryable tail before a write starts.
    pub fn remember_pending_tail(
        &mut self,
        conversation: ConversationId,
        combined: Vec<TranscriptEntry>,
    ) {
        self.pending_conv = Some(conversation);
        self.pending_entries = combined;
    }

    /// Apply a committed append without re-reading the workspace directory. The
    /// pending tail is cleared only for the conversation that was written, the
    /// active transcript is replaced only when it is still that conversation,
    /// and the sidebar summary is updated in place.
    pub fn record_appended_conversation(&mut self, conversation: Conversation) {
        let id = conversation.id;
        let summary = ConversationSummary::from(&conversation);
        if self.pending_conv == Some(id) {
            self.pending_entries.clear();
            self.pending_conv = None;
        }
        if self.active_conv == Some(id)
            || self
                .conversation
                .as_ref()
                .is_some_and(|current| current.id == id)
        {
            self.conversation = Some(conversation);
        }
        upsert_summary_value(&mut self.convs, summary);
    }

    /// Select a freshly created or opened conversation, incrementally adding
    /// its summary and clearing any old pending tail.
    pub fn activate_conversation(&mut self, conversation: Conversation) {
        let summary = ConversationSummary::from(&conversation);
        self.active_conv = Some(conversation.id);
        self.conversation = Some(conversation);
        self.pending_entries.clear();
        self.pending_conv = None;
        upsert_summary_value(&mut self.convs, summary);
    }

    /// Apply a turn that was appended into a fresh continuation conversation
    /// because the previous chat was full. The previous chat file stays
    /// untouched; if it is still active, the UI follows the continuation so
    /// the just-completed turn stays in order and visible. The pending tail is
    /// cleared exactly once, and the new continuation summary is inserted.
    pub fn record_continued_conversation(
        &mut self,
        previous: ConversationId,
        conversation: Conversation,
    ) {
        let id = conversation.id;
        let summary = ConversationSummary::from(&conversation);
        if self.pending_conv == Some(previous) || self.pending_conv == Some(id) {
            self.pending_entries.clear();
            self.pending_conv = None;
        }
        let was_active = self.active_conv == Some(previous)
            || self
                .conversation
                .as_ref()
                .is_some_and(|current| current.id == previous);
        if was_active {
            self.active_conv = Some(id);
            self.conversation = Some(conversation);
        }
        upsert_summary_value(&mut self.convs, summary);
    }

    /// Apply one committed delete/recovery outcome to the active workspace. The
    /// active conversation is replaced or cleared only when the deleted chat
    /// was selected; returns true if the selection changed so callers reset
    /// build authorization and render caches.
    pub fn apply_delete_chat_recovery(
        &mut self,
        id: ConversationId,
        recovery: &DeleteChatRecovery,
    ) -> bool {
        let previous_active = self.active_conv;
        remove_conversation_summary(&mut self.convs, id);
        self.pending_entries.clear();
        self.pending_conv = None;
        let mut changed_active = false;
        if let Some(conversation) = recovery.created.clone() {
            let next_id = conversation.id;
            self.activate_conversation(conversation);
            changed_active = previous_active != Some(next_id);
        } else if let Some(conversation) = recovery.opened.clone() {
            let next_id = conversation.id;
            self.activate_conversation(conversation);
            changed_active = previous_active != Some(next_id);
        } else if previous_active.is_none() || previous_active == Some(id) {
            // Deletion committed but no replacement could be opened or created.
            // Clear the stale selection instead of pointing at a deleted chat.
            self.active_conv = None;
            self.conversation = None;
            changed_active = previous_active.is_some();
        }
        changed_active
    }

    /// Clear a permanently unstorable tail after a full recovery copy was
    /// written. Returns true when the tail belonged to `conversation`.
    pub fn clear_pending_after_recovery(&mut self, conversation: ConversationId) -> bool {
        if self.pending_conv == Some(conversation) {
            self.pending_entries.clear();
            self.pending_conv = None;
            true
        } else {
            false
        }
    }
}

impl AgentSession {
    pub fn dispatch(
        &mut self,
        turn: Turn,
        limits: crate::store::ConversationLimits,
        history: looseleaf::supervision_git::History,
    ) -> Result<RunId, String> {
        if self.run.is_some() {
            return Err("A reply is already in progress.".into());
        }
        let Turn {
            request,
            conversation,
            user_entry,
            mode,
            graph_build,
            action,
        } = turn;
        if request.access != mode.access()
            || (graph_build && mode != ComposerMode::Build)
            || action
                .as_ref()
                .is_some_and(|a| a.build != (mode == ComposerMode::Build))
        {
            return Err("The request no longer matches the approved access.".into());
        }
        let Some((storage_budget_bytes, storage_cost_bytes)) =
            turn_storage_budget(&user_entry, limits)
        else {
            return Err(turn_entry_storage_refusal(limits, "message"));
        };
        let workspace = request.workspace.clone();
        let lifecycle = Lifecycle::new(String::new());
        let id = lifecycle.id;
        let model = request.model.clone();
        let run = agent::start_supervised(request, history);
        self.run = Some(ActiveRun {
            lifecycle,
            run,
            model,
            workspace,
            conversation,
            user_entry,
            segments: Vec::new(),
            mode,
            graph_build,
            action,
            started: Instant::now(),
            last_tick_secs: 0,
            storage_cost_bytes,
            storage_budget_bytes,
            storage_stopped: false,
        });
        Ok(id)
    }

    pub fn pump(&mut self, id: RunId) -> Option<LiveDrainResult> {
        let run = self.run.as_mut()?;
        run.lifecycle.current(id)?;
        let drain = run.drain_events(RUN_PUMP_MAX_EVENTS, RUN_PUMP_MAX_BYTES);
        let mut changed = drain.changed;

        let disconnected_without_done = drain.disconnected_without_done;
        let storage_limited = drain.storage_limited;

        if storage_limited {
            run.run.cancel();
            return Some(drain);
        }

        if disconnected_without_done && !run.lifecycle.cancelled() {
            run.segments.push(LiveSegment::Error(
                "The agent stopped unexpectedly before reporting completion.".to_string(),
            ));
            changed = true;
        }

        // Keep the elapsed readout (and its animation) moving even while the
        // backend is silent, without repainting on every poll tick.
        let elapsed = run.elapsed_secs();
        if elapsed != run.last_tick_secs {
            run.last_tick_secs = elapsed;
            changed = true;
        }

        Some(LiveDrainResult { changed, ..drain })
    }

    pub fn stop(&mut self) -> Option<LiveDrainResult> {
        let run = self.run.as_mut()?;
        Some(run.cancel_and_drain_queued())
    }

    pub fn settle(&mut self) -> Option<(ActiveRun, Terminal)> {
        let mut run = self.run.take()?;
        let outcome = if run.storage_stopped {
            Terminal::StorageLimit
        } else if run
            .segments
            .iter()
            .any(|s| matches!(s, LiveSegment::Error(_)))
        {
            Terminal::Failed
        } else {
            Terminal::Completed
        };
        let terminal = run.lifecycle.finish(run.lifecycle.id, outcome)?;
        Some((run, terminal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn ask_refuses_build_and_stale_pumps_cannot_drain_the_next_turn() {
        let dir = tempfile::tempdir().unwrap();
        // Empty prompt fails validation before any provider can be launched.
        let turn = |access| Turn {
            request: agent::Request {
                model: persist::first_launch_model(),
                local: LocalConfig {
                    base_url: String::new(),
                    key_env: String::new(),
                },
                workspace: dir.path().to_owned(),
                prompt: String::new(),
                images: vec![],
                access,
            },
            conversation: ConversationId::new(),
            user_entry: action_entry("test", "test", false),
            mode: ComposerMode::Ask,
            graph_build: false,
            action: None,
        };
        let mut session = AgentSession::default();
        let dispatch = |session: &mut AgentSession, access| {
            session.dispatch(turn(access), Default::default(), Default::default())
        };
        assert!(dispatch(&mut session, agent::Access::Build).is_err());
        assert!(session.run.is_none());
        let first = dispatch(&mut session, agent::Access::Ask).unwrap();
        session.stop().unwrap();
        session.stop().unwrap();
        assert_eq!(session.settle().unwrap().1, Terminal::Cancelled);
        assert!(session.settle().is_none());
        let next = dispatch(&mut session, agent::Access::Ask).unwrap();
        assert!(session.pump(first).is_none());
        let run = session.run.as_ref().unwrap();
        assert_eq!(run.lifecycle.id, next);
        assert!(run.segments.is_empty());
        assert!(!run.lifecycle.cancelled());
    }
}

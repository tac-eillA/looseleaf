//! Session state survives UI callbacks. The editor alone owns the live graph.
use super::{
    canvas_ops::{GraphSaveOutcome, PendingGraphSave, needs_graph_flush},
    persist::{self, AutosaveGate, CommitOutcome},
    state::{LocalDraftOwnership, WorkspaceState},
};
use crate::{graph::Graph, store::Store};
use looseleaf::canvases::{CanvasBook, CanvasGraph, GraphRevision};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

const LOCAL_DRAFT_FILE: &str = "draft-graph.json";

/// Workspace state and its canvas index are installed together.
#[derive(Default)]
pub(super) struct WorkspaceSession {
    loaded: Option<(WorkspaceState, CanvasBook)>,
}
impl WorkspaceSession {
    pub fn open(&mut self, state: WorkspaceState, book: CanvasBook) {
        self.loaded = Some((state, book));
    }

    pub fn active(&self) -> Option<&WorkspaceState> {
        self.loaded.as_ref().map(|(state, _)| state)
    }

    pub fn active_mut(&mut self) -> Option<&mut WorkspaceState> {
        self.loaded.as_mut().map(|(state, _)| state)
    }

    pub fn book(&self) -> Option<&CanvasBook> {
        self.loaded.as_ref().map(|(_, book)| book)
    }

    pub fn replace_book(&mut self, book: CanvasBook) {
        let (_, current) = self
            .loaded
            .as_mut()
            .expect("canvas operation requires a loaded workspace");
        *current = book;
    }

    pub fn local_draft_path(store: Option<&Store>) -> Option<PathBuf> {
        store.map(|store| store.root().join(LOCAL_DRAFT_FILE))
    }

    pub fn target(&self, store: Option<&Store>) -> Result<PathBuf, String> {
        let store = store.ok_or("local storage is unavailable")?;
        Ok(match self.book() {
            Some(book) => book.active_path(),
            None => store.root().join(LOCAL_DRAFT_FILE),
        })
    }
}

/// The untouched baseline is the starter graph or an empty graph. Any ink
/// counts as content even when there are no nodes, so a graphics-only draft is
/// never treated as pristine or silently discarded.
pub(super) fn graph_is_pristine(graph: &Graph) -> bool {
    graph.strokes().is_empty() && (*graph == Graph::starter() || *graph == Graph::new())
}

/// A successful Save As copy of one exact graph revision. Closing may use it
/// only while it still matches the current in-memory graph and the file on
/// disk still contains exactly that exported graph.
#[derive(Debug, Clone)]
struct RescueCopy {
    path: PathBuf,
    graph: Graph,
}

impl RescueCopy {
    /// True only when the rescued snapshot is the exact current graph revision.
    fn covers(&self, current: &Graph) -> bool {
        &self.graph == current
    }
}

/// Autosave state for the workspace graph document.
#[derive(Debug, Clone)]
struct GraphDoc {
    /// Human readable document title (workspace graph or imported file stem).
    title: String,
    /// File the graph was imported from or last exported to, if any.
    external_path: Option<PathBuf>,
    /// A change has not been written to the workspace autosave slot yet.
    dirty: bool,
    /// Sequence number of the newest change (from the autosave gate).
    change_seq: u64,
    /// Sequence number of the background write currently in flight, if any.
    write_seq: Option<u64>,
    /// Sequence number that was last committed successfully.
    saved_seq: u64,
    /// Monotonic time of the last successful save (for status text).
    last_saved: Option<Instant>,
    /// Last autosave error, cleared by the next successful write.
    error: Option<String>,
    /// The graph still equals the untouched starter/draft baseline.
    pristine: bool,
    /// A verified external Save As copy of the exact current graph, if any.
    /// Recording one never marks the workspace autosave slot as saved.
    rescue: Option<RescueCopy>,
    /// Exact local draft revision carried into this workspace, if any.
    carried_draft: Option<LocalDraftOwnership>,
}

impl GraphDoc {
    fn starter() -> Self {
        Self {
            title: "Starter graph".to_string(),
            external_path: None,
            dirty: false,
            change_seq: 0,
            write_seq: None,
            saved_seq: 0,
            last_saved: None,
            error: None,
            pristine: true,
            rescue: None,
            carried_draft: None,
        }
    }

    /// A fresh document with no save history. `title` names the document.
    fn fresh(title: impl Into<String>, external_path: Option<PathBuf>) -> Self {
        Self {
            title: title.into(),
            external_path,
            dirty: true,
            change_seq: 0,
            write_seq: None,
            saved_seq: 0,
            last_saved: None,
            error: None,
            pristine: false,
            rescue: None,
            carried_draft: None,
        }
    }

    /// Record a successful Save As only when it exported the exact current
    /// graph and the destination is not the autosave slot itself. Failed or
    /// cancelled saves never call this, and saving a rescue copy leaves the
    /// workspace/draft dirty and error state untouched.
    fn record_rescue_copy(
        &mut self,
        path: PathBuf,
        saved_graph: Graph,
        current: &Graph,
        is_autosave_slot: bool,
    ) -> bool {
        if is_autosave_slot || &saved_graph != current {
            return false;
        }
        self.rescue = Some(RescueCopy {
            path,
            graph: saved_graph,
        });
        true
    }

    /// Invalidate a rescue copy after the graph changes.
    fn clear_rescue_copy(&mut self) {
        self.rescue = None;
    }
}

/// Result of applying an asynchronous graph save outcome to `GraphDoc`.
#[derive(Debug)]
pub(super) enum AsyncGraphSaveStatus {
    /// The captured graph was committed (or the document was already clean).
    Saved,
    /// A newer edit landed, or another write superseded this one. The current
    /// edits remain dirty and must be autosaved again.
    Retry,
    /// The save failed or conflicted; local edits stay in memory.
    Failed(String),
}

/// State-only result of applying one graph-save outcome to a [`GraphDoc`].
pub(super) struct AppliedGraphSaveOutcome {
    pub status: AsyncGraphSaveStatus,
    clear_carried_draft: bool,
    pub notify: bool,
}

/// Apply a save outcome to document state only. Shared by transition
/// and canvas-op completion paths so cancelled/close-failed transitions settle
/// exactly like live ones without installing any transition UI.
fn apply_graph_save_outcome_to_doc(
    doc: &mut GraphDoc,
    save_seq: u64,
    saved_change_seq: u64,
    outcome: GraphSaveOutcome,
) -> AppliedGraphSaveOutcome {
    if doc.write_seq != Some(save_seq) {
        // Another save/flush replaced us. Proceed only if the graph is
        // already clean for the current revision.
        let status = if !doc.dirty && doc.write_seq.is_none() && doc.error.is_none() {
            AsyncGraphSaveStatus::Saved
        } else if let Some(err) = doc.error.clone() {
            AsyncGraphSaveStatus::Failed(err)
        } else {
            AsyncGraphSaveStatus::Retry
        };
        return AppliedGraphSaveOutcome {
            status,
            clear_carried_draft: false,
            notify: false,
        };
    }
    apply_owned_save(doc, saved_change_seq, outcome)
}

/// Both synchronous flushes and matched worker completions own the write.
fn apply_owned_save(
    doc: &mut GraphDoc,
    saved_change_seq: u64,
    outcome: GraphSaveOutcome,
) -> AppliedGraphSaveOutcome {
    match outcome {
        GraphSaveOutcome::Committed => {
            doc.last_saved = Some(Instant::now());
            if doc.change_seq == saved_change_seq {
                doc.saved_seq = saved_change_seq;
                doc.dirty = false;
                doc.write_seq = None;
                doc.error = None;
                AppliedGraphSaveOutcome {
                    status: AsyncGraphSaveStatus::Saved,
                    clear_carried_draft: true,
                    notify: true,
                }
            } else {
                // An edit landed after the commit; keep the newer graph dirty
                // so it is never lost or overwritten.
                doc.write_seq = None;
                doc.dirty = true;
                AppliedGraphSaveOutcome {
                    status: AsyncGraphSaveStatus::Retry,
                    clear_carried_draft: false,
                    notify: true,
                }
            }
        }
        GraphSaveOutcome::CommittedWithWarning(warning) => {
            let message = format!(
                "Saved with a durability warning: {warning}. Your edits are on disk, but the save may not survive a crash or power loss; try saving again."
            );
            doc.last_saved = Some(Instant::now());
            doc.error = Some(message.clone());
            doc.dirty = true;
            doc.write_seq = None;
            AppliedGraphSaveOutcome {
                status: AsyncGraphSaveStatus::Failed(message),
                clear_carried_draft: false,
                notify: true,
            }
        }
        GraphSaveOutcome::Conflict(message) => {
            let message = format!("Save conflict: {message}");
            doc.error = Some(message.clone());
            doc.dirty = true;
            doc.write_seq = None;
            AppliedGraphSaveOutcome {
                status: AsyncGraphSaveStatus::Failed(message),
                clear_carried_draft: false,
                notify: true,
            }
        }
        GraphSaveOutcome::Superseded => {
            doc.write_seq = None;
            if doc.change_seq == saved_change_seq && !doc.dirty && doc.error.is_none() {
                AppliedGraphSaveOutcome {
                    status: AsyncGraphSaveStatus::Saved,
                    clear_carried_draft: false,
                    notify: false,
                }
            } else {
                doc.dirty = true;
                AppliedGraphSaveOutcome {
                    status: AsyncGraphSaveStatus::Retry,
                    clear_carried_draft: false,
                    notify: true,
                }
            }
        }
        GraphSaveOutcome::Failed(err) => {
            doc.write_seq = None;
            doc.dirty = true;
            doc.error = Some(err.clone());
            AppliedGraphSaveOutcome {
                status: AsyncGraphSaveStatus::Failed(err),
                clear_carried_draft: false,
                notify: true,
            }
        }
    }
}

/// Settle a cancelled/mismatched transition's save result only when this save
/// sequence is still the live document's outstanding write. This prevents a
/// close-failed early return from wedging `write_seq` forever while ensuring a
/// stale result can never mutate a newer document or a newer in-flight write.
fn settle_cancelled_doc_save(
    doc: &mut GraphDoc,
    save_seq: u64,
    saved_change_seq: u64,
    outcome: GraphSaveOutcome,
) -> Option<AppliedGraphSaveOutcome> {
    if doc.write_seq != Some(save_seq) {
        return None;
    }
    Some(apply_graph_save_outcome_to_doc(
        doc,
        save_seq,
        saved_change_seq,
        outcome,
    ))
}

pub(super) struct AutosaveCompletion {
    pub retry: Option<u64>,
    pub banner: Option<String>,
}

/// Keep a single gate across document replacements so old workers and timers
/// can never acquire a new document's write authority.
pub(super) struct DocumentSession {
    doc: GraphDoc,
    gate: Arc<AutosaveGate>,
    local_draft_loaded: bool,
}
impl DocumentSession {
    pub fn new() -> Self {
        Self {
            doc: GraphDoc::starter(),
            gate: Arc::new(AutosaveGate::new()),
            local_draft_loaded: false,
        }
    }

    pub fn worker_gate(&self) -> Arc<AutosaveGate> {
        self.gate.clone()
    }

    pub fn copy_guard(&self) -> persist::SaveCopyGuard {
        self.gate.save_copy_guard()
    }

    pub fn set_managed_root(&self, path: &Path) {
        self.gate.set_managed_root(path)
    }

    pub fn invalidate_writes(&self) {
        self.gate.begin();
    }

    pub fn close(&self) {
        self.gate.clear_authority()
    }

    pub fn bind_local(&self, path: PathBuf, revision: GraphRevision) {
        let lock = persist::local_draft_lock_path(&path);
        self.gate.set_local_draft_authority(path, lock, revision);
    }

    pub fn draft_revision(&self) -> Option<GraphRevision> {
        self.gate.owned_local_draft_revision()
    }

    pub fn forget_draft(&self, revision: &GraphRevision) {
        self.gate.forget_local_draft_ownership(revision)
    }

    pub fn restore_draft(&mut self) {
        self.doc = GraphDoc::fresh("Local draft", None);
        self.doc.dirty = false;
        self.local_draft_loaded = true;
    }

    /// Rebind before accepting any saves from the replacement editor. Only a
    /// durable commit of this document can release its carried draft.
    pub fn load_canvas(
        &mut self,
        title: String,
        graph: &Graph,
        handle: Option<CanvasGraph>,
        draft: Option<LocalDraftOwnership>,
    ) {
        if let Some(handle) = handle {
            self.gate.set_workspace_authority(handle);
        } else {
            // Without a preflight handle retain the previous authority. A mismatched
            // target must conflict, never fall through to an unguarded write.
            self.invalidate_writes();
        }
        self.doc = GraphDoc::starter();
        self.doc.title = title;
        self.doc.pristine = draft.is_none() && graph_is_pristine(graph);
        self.local_draft_loaded = draft.is_some();
        self.doc.dirty = draft.is_some();
        self.doc.carried_draft = draft;
    }

    pub fn replace(&mut self, title: String, path: Option<PathBuf>, pristine: bool) {
        self.doc = GraphDoc::fresh(title, path);
        self.doc.pristine = pristine;
    }

    pub fn local_draft_loaded(&self) -> bool {
        self.local_draft_loaded
    }

    pub fn pristine(&self) -> bool {
        self.doc.pristine
    }

    pub fn title(&self) -> &str {
        &self.doc.title
    }

    pub fn rename(&mut self, title: String) {
        self.doc.title = title;
    }

    pub fn external_path(&self) -> Option<&Path> {
        self.doc.external_path.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.doc.change_seq
    }

    pub fn dirty(&self) -> bool {
        self.doc.dirty
    }

    pub fn writing(&self) -> bool {
        self.doc.write_seq.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.doc.error.as_deref()
    }

    pub fn pending(&self) -> bool {
        self.dirty() || self.writing() || self.error().is_some()
    }

    pub fn edited(&mut self, graph: &Graph, local: bool) {
        self.doc.pristine = graph_is_pristine(graph);
        self.doc.clear_rescue_copy();
        if local && !self.pristine() {
            self.doc.title = "Local draft".into();
        }
    }

    /// Edits and explicit retries both supersede earlier debounce timers.
    pub fn mark_dirty(&mut self) -> u64 {
        let seq = self.gate.begin();
        self.doc.change_seq = seq;
        self.doc.dirty = true;
        self.doc.error = None;
        seq
    }

    pub fn retry_revision(&self) -> Option<u64> {
        (self.dirty()
            && self.error().is_none()
            && !self.writing()
            && self.revision() != self.doc.saved_seq)
            .then_some(self.revision())
    }

    pub fn begin_autosave(&mut self, seq: u64, target: Result<PathBuf, String>) -> Option<PathBuf> {
        if self.revision() != seq || self.doc.saved_seq == seq || self.writing() {
            return None;
        }
        match target {
            Ok(path) => {
                self.doc.write_seq = Some(seq);
                Some(path)
            }
            Err(err) => {
                self.doc.error = Some(err);
                None
            }
        }
    }

    /// Transition jobs use a new gate token but capture the existing edit
    /// revision. A later edit must survive even a successful completion.
    pub fn begin_flush(
        &mut self,
        materialize: bool,
        target: Result<PathBuf, String>,
        graph: &Graph,
    ) -> Result<Option<PendingGraphSave>, String> {
        if !materialize && !self.pending() {
            return Ok(None);
        }
        let path = target?;
        if !needs_graph_flush(
            self.dirty(),
            self.writing(),
            self.error().is_some(),
            materialize,
            materialize && path.exists(),
        ) {
            return Ok(None);
        }
        let save_seq = self.gate.begin();
        self.doc.write_seq = Some(save_seq);
        self.doc.dirty = true;
        self.doc.error = None;
        Ok(Some(PendingGraphSave {
            save_seq,
            change_seq: self.revision(),
            path,
            graph: graph.clone(),
        }))
    }

    pub fn finish_flush(
        &mut self,
        seq: u64,
        revision: u64,
        result: GraphSaveOutcome,
    ) -> AppliedGraphSaveOutcome {
        let applied = apply_graph_save_outcome_to_doc(&mut self.doc, seq, revision, result);
        if applied.clear_carried_draft {
            self.clear_carried_draft();
        }
        applied
    }

    pub fn settle_cancelled(
        &mut self,
        seq: u64,
        revision: u64,
        result: GraphSaveOutcome,
    ) -> Option<AsyncGraphSaveStatus> {
        let applied = settle_cancelled_doc_save(&mut self.doc, seq, revision, result)?;
        if applied.clear_carried_draft {
            self.clear_carried_draft();
        }
        Some(applied.status)
    }

    fn clear_carried_draft(&mut self) {
        let Some(carried) = self.doc.carried_draft.take() else {
            return;
        };
        self.local_draft_loaded = false;
        let _ = persist::remove_local_draft_if_revision(&carried.path, &carried.revision);
        self.forget_draft(&carried.revision);
    }

    pub fn finish_autosave(
        &mut self,
        seq: u64,
        result: anyhow::Result<CommitOutcome>,
    ) -> Option<AutosaveCompletion> {
        if self.doc.write_seq != Some(seq) {
            // A newer transition, close flush or autosave superseded us.
            return None;
        }
        self.doc.write_seq = None;

        let mut committed_current = false;
        let mut banner: Option<String> = None;
        match result {
            Ok(CommitOutcome::Committed) => {
                self.doc.last_saved = Some(Instant::now());
                if self.doc.change_seq == seq {
                    self.doc.saved_seq = seq;
                    self.doc.dirty = false;
                    self.doc.error = None;
                    committed_current = true;
                }
            }
            Ok(CommitOutcome::CommittedWithWarning(warning)) => {
                // The exact bytes are on disk, but the directory sync failed.
                // Warn honestly and keep the document dirty so a retry can make
                // the save durable; never mark newer edits as saved.
                self.doc.last_saved = Some(Instant::now());
                if self.doc.change_seq == seq {
                    self.doc.saved_seq = seq;
                    self.doc.dirty = true;
                    let message = format!(
                        "Autosaved with a durability warning: {warning}. Your edits are on disk, but the save may not survive a crash or power loss; click to retry a durable save."
                    );
                    self.doc.error = Some(message.clone());
                    banner = Some(message);
                }
            }
            Ok(CommitOutcome::Conflict(message)) => {
                // Another workspace instance changed or deleted this canvas.
                // Keep every local edit and leave the document dirty; Save As
                // remains available while a retry cannot overwrite the winner.
                self.doc.dirty = true;
                let banner_message = format!("Autosave conflict: {message}");
                self.doc.error = Some(banner_message.clone());
                banner = Some(banner_message);
            }
            Ok(CommitOutcome::Superseded) => {}
            Err(err) => {
                self.doc.error = Some(format!("{err:#}"));
                self.doc.dirty = true;
            }
        }
        if committed_current {
            self.clear_carried_draft();
        }

        Some(AutosaveCompletion {
            retry: self.retry_revision().filter(|latest| *latest != seq),
            banner,
        })
    }

    pub fn flush_now(&mut self, path: &Path, json: &str) -> Result<(), String> {
        let outcome = match self.gate.flush(path, json) {
            Ok(CommitOutcome::Committed) => GraphSaveOutcome::Committed,
            Ok(CommitOutcome::CommittedWithWarning(warning)) => {
                GraphSaveOutcome::CommittedWithWarning(warning)
            }
            Ok(CommitOutcome::Conflict(message)) => GraphSaveOutcome::Conflict(message),
            Ok(CommitOutcome::Superseded) => GraphSaveOutcome::Failed(
                "The save was superseded by a newer write; your edits were kept.".into(),
            ),
            Err(err) => GraphSaveOutcome::Failed(format!("{err:#}")),
        };
        let revision = self.revision();
        let applied = apply_owned_save(&mut self.doc, revision, outcome);
        match applied.status {
            AsyncGraphSaveStatus::Saved => {
                self.clear_carried_draft();
                Ok(())
            }
            AsyncGraphSaveStatus::Failed(message) => Err(message),
            AsyncGraphSaveStatus::Retry => {
                unreachable!("a synchronous flush owns the current revision")
            }
        }
    }

    /// A successful external export can authorize close, but never settles
    /// the workspace save or releases a carried draft.
    pub fn record_export(
        &mut self,
        path: PathBuf,
        saved: Graph,
        current: &Graph,
        workspace_title: Option<String>,
        is_slot: bool,
    ) -> bool {
        if &saved != current {
            return false;
        }
        if let Some(title) = workspace_title {
            self.doc.title = title;
            self.doc.external_path = Some(path.clone());
            self.doc.pristine = graph_is_pristine(current);
        }
        self.doc.record_rescue_copy(path, saved, current, is_slot)
    }

    pub fn has_rescue(&self) -> bool {
        self.doc.rescue.is_some()
    }

    pub fn verify_rescue(&self, current: &Graph) -> Result<(), String> {
        let Some(rescue) = self.doc.rescue.as_ref() else {
            return Err("no external copy of this graph has been saved yet".to_string());
        };

        if !rescue.covers(current) {
            return Err(
                "the saved copy is from a different graph revision than the current edits"
                    .to_string(),
            );
        }
        let expected = current
            .to_json()
            .map_err(|err| format!("the current graph could not be serialized: {err:#}"))?;
        persist::verify_rescue_copy_bytes(&rescue.path, &expected)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rescue_copy_requires_the_exact_current_graph_outside_the_autosave_slot() {
        let graph = Graph::new();
        let other = Graph::starter();
        let path = PathBuf::from("/tmp/rescue-copy.json");
        let mut doc = GraphDoc::fresh("Workspace graph", None);

        // A Save As of an older/different revision cannot waive protection.
        assert!(!doc.record_rescue_copy(path.clone(), other.clone(), &graph, false));
        assert!(doc.rescue.is_none());

        // Saving into the workspace/draft slot is not an external rescue copy.
        assert!(!doc.record_rescue_copy(path.clone(), graph.clone(), &graph, true));
        assert!(doc.rescue.is_none());

        // A successful Save As of the exact current revision does record it.
        assert!(doc.record_rescue_copy(path.clone(), graph.clone(), &graph, false));
        let rescue = doc.rescue.as_ref().expect("rescue copy recorded");
        assert_eq!(rescue.path, path);
        assert!(rescue.covers(&graph));
        assert!(!rescue.covers(&other));
    }

    #[test]
    fn recording_a_rescue_copy_does_not_mark_the_workspace_slot_as_saved() {
        let graph = Graph::new();
        let mut doc = GraphDoc::fresh("Workspace graph", None);
        doc.error = Some("permission denied".to_string());
        doc.change_seq = 7;
        doc.saved_seq = 3;

        assert!(doc.record_rescue_copy(
            PathBuf::from("/tmp/rescue-copy.json"),
            graph.clone(),
            &graph,
            false,
        ));
        assert!(doc.dirty);
        assert_eq!(doc.error.as_deref(), Some("permission denied"));
        assert_eq!(doc.change_seq, 7);
        assert_eq!(doc.saved_seq, 3);
        assert!(doc.last_saved.is_none());

        // The next graph edit clears the rescue copy and re-arms loss protection.
        doc.clear_rescue_copy();
        assert!(doc.rescue.is_none());
    }

    #[test]
    fn a_failed_or_cancelled_save_as_leaves_no_rescue_copy() {
        let doc = GraphDoc::fresh("Workspace graph", None);
        assert!(doc.rescue.is_none());
    }

    #[test]
    fn failed_save_can_retry_without_an_old_completion_clearing_the_retry() {
        let mut doc = DocumentSession::new();
        let revision = doc.mark_dirty();
        let graph = Graph::new();
        let job = doc
            .begin_flush(false, Ok("canvas".into()), &graph)
            .unwrap()
            .unwrap();
        let failure = doc.finish_flush(
            job.save_seq,
            job.change_seq,
            GraphSaveOutcome::Failed("full".into()),
        );
        assert!(matches!(failure.status, AsyncGraphSaveStatus::Failed(_)));
        assert!(doc.dirty() && !doc.writing());
        let retry = doc
            .begin_flush(false, Ok("canvas".into()), &graph)
            .unwrap()
            .unwrap();
        assert!(
            doc.settle_cancelled(job.save_seq, revision, GraphSaveOutcome::Committed)
                .is_none()
        );
        assert!(doc.writing());
        let result = doc.finish_flush(
            retry.save_seq,
            retry.change_seq,
            GraphSaveOutcome::Committed,
        );
        assert!(matches!(result.status, AsyncGraphSaveStatus::Saved));
        assert!(!doc.pending());
        assert_eq!(doc.doc.saved_seq, revision);
    }

    #[test]
    fn close_failure_cancelled_transition_settles_conflict_and_failure_without_wedging() {
        // Replay: a transition started an async flush (write_seq Some), close
        // cancelled the transition, then an earlier chat/memory flush failed
        // and kept the window open. Its late completion must still settle the
        // document's outstanding write, including conflicts/failures, while
        // installing no transition UI.
        let mut doc = GraphDoc::starter();
        doc.dirty = true;
        doc.change_seq = 7;
        doc.saved_seq = 5;
        doc.write_seq = Some(41);

        let conflict = settle_cancelled_doc_save(
            &mut doc,
            41,
            7,
            GraphSaveOutcome::Conflict("remote changed".to_string()),
        )
        .expect("cancelled transition still owns the live write");
        let AsyncGraphSaveStatus::Failed(message) = conflict.status else {
            panic!("conflict must surface as a failed settle status");
        };
        assert!(
            message.contains("Save conflict: remote changed"),
            "{message}"
        );
        assert_eq!(doc.write_seq, None, "write_seq must be cleared");
        assert!(doc.dirty, "local edits stay dirty for retry");
        assert!(
            doc.error.is_some(),
            "conflict remains visible for manual retry"
        );
        assert!(!conflict.clear_carried_draft);

        // A failure outcome likewise clears the in-flight slot rather than
        // wedging begin_autosave forever.
        doc.error = None;
        doc.write_seq = Some(42);
        let failed = settle_cancelled_doc_save(
            &mut doc,
            42,
            7,
            GraphSaveOutcome::Failed("disk full".to_string()),
        )
        .expect("cancelled transition failure settles");
        assert!(matches!(failed.status, AsyncGraphSaveStatus::Failed(_)));
        assert_eq!(doc.write_seq, None);
        assert!(doc.dirty);
        assert!(
            doc.error
                .as_deref()
                .is_some_and(|e| e.contains("disk full")),
            "{:?}",
            doc.error
        );
    }

    #[test]
    fn cancelled_transition_settles_newer_edits_for_retry_and_ignores_mismatched_write() {
        let mut doc = GraphDoc::starter();
        doc.dirty = true;
        doc.change_seq = 9;
        doc.saved_seq = 6;
        doc.write_seq = Some(50);

        // The saved revision committed, but a newer edit landed; the old
        // outcome must keep the newer graph dirty and make autosave retry live.
        let committed = settle_cancelled_doc_save(&mut doc, 50, 6, GraphSaveOutcome::Committed)
            .expect("same document+write sequence settles");
        assert!(matches!(committed.status, AsyncGraphSaveStatus::Retry));
        assert_eq!(doc.write_seq, None);
        assert!(doc.dirty);
        assert_eq!(doc.change_seq, 9);
        assert!(doc.error.is_none());

        // Superseded with newer dirty edits also yields a retryable state.
        doc.write_seq = Some(51);
        let superseded = settle_cancelled_doc_save(&mut doc, 51, 6, GraphSaveOutcome::Superseded)
            .expect("matching superseded write settles");
        assert!(matches!(superseded.status, AsyncGraphSaveStatus::Retry));
        assert_eq!(doc.write_seq, None);
        assert!(doc.dirty);
        assert!(doc.error.is_none());

        // An older outcome arriving while a newer write owns write_seq must be
        // ignored entirely: no state, error, or write-sequence mutation.
        doc.write_seq = Some(52);
        doc.dirty = true;
        doc.error = None;
        let stale = settle_cancelled_doc_save(
            &mut doc,
            51,
            6,
            GraphSaveOutcome::Failed("stale failure".to_string()),
        );
        assert!(stale.is_none());
        assert_eq!(doc.write_seq, Some(52));
        assert!(doc.dirty);
        assert!(doc.error.is_none());

        // Exact current commit clears dirty and authorizes carried-draft cleanup.
        doc.change_seq = 10;
        doc.saved_seq = 9;
        doc.write_seq = Some(53);
        let clean = settle_cancelled_doc_save(&mut doc, 53, 10, GraphSaveOutcome::Committed)
            .expect("exact current commit settles");
        assert!(matches!(clean.status, AsyncGraphSaveStatus::Saved));
        assert!(clean.clear_carried_draft);
        assert_eq!(doc.write_seq, None);
        assert!(!doc.dirty);
        assert_eq!(doc.saved_seq, 10);
        assert!(doc.error.is_none());
    }
    #[test]
    fn edit_during_autosave_and_failed_retry_keep_the_latest_revision() {
        let mut doc = DocumentSession::new();
        let first = doc.mark_dirty();
        doc.begin_autosave(first, Ok("draft".into())).unwrap();
        let latest = doc.mark_dirty();
        assert!(doc.begin_autosave(latest, Ok("draft".into())).is_none());
        let completion = doc
            .finish_autosave(first, Ok(CommitOutcome::Committed))
            .unwrap();
        assert_eq!(completion.retry, Some(latest));
        assert!(doc.dirty());
        doc.begin_autosave(latest, Ok("draft".into())).unwrap();
        doc.finish_autosave(latest, Err(anyhow::anyhow!("disk full")))
            .unwrap();
        assert_eq!(doc.error(), Some("disk full"));
        assert!(doc.retry_revision().is_none());
        let retry = doc.mark_dirty();
        doc.begin_autosave(retry, Ok("draft".into())).unwrap();
        assert!(
            doc.finish_autosave(latest, Ok(CommitOutcome::Committed))
                .is_none()
        );
        assert!(doc.writing());
        doc.finish_autosave(retry, Ok(CommitOutcome::Committed))
            .unwrap();
        assert!(!doc.pending());
    }

    #[test]
    fn layout_only_edit_advances_the_document_and_saves_new_positions() {
        let data = tempfile::tempdir().unwrap();
        let store = Store::open_at(data.path()).unwrap();
        let path = WorkspaceSession::default().target(Some(&store)).unwrap();
        let mut doc = DocumentSession::new();
        doc.bind_local(path.clone(), GraphRevision::missing());
        let original = Graph::starter();
        let mut graph = original.clone();
        let before = doc.revision();
        graph
            .move_nodes(&[(graph.nodes()[0].id, 73., -41.)])
            .unwrap();
        assert_eq!(graph.brief_inputs(), original.brief_inputs());
        doc.edited(&graph, true);
        doc.mark_dirty();
        assert!(doc.dirty());
        assert_ne!(doc.revision(), before);
        doc.flush_now(&path, &graph.to_json().unwrap()).unwrap();
        assert_eq!(Graph::load_from_path(&path).unwrap(), graph);
        assert!(!doc.dirty());
    }

    #[test]
    fn rescue_requires_intact_bytes_and_expires_on_edit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copy.json");
        let graph = Graph::starter();
        let mut doc = DocumentSession::new();
        doc.mark_dirty();
        let json = graph.to_json().unwrap();
        doc.copy_guard().write(&path, json.as_bytes()).unwrap();
        assert!(!doc.record_export(path.clone(), graph.clone(), &graph, None, true));
        assert!(doc.record_export(path.clone(), graph.clone(), &graph, None, false));
        doc.verify_rescue(&graph).unwrap();
        assert!(doc.pending());
        std::fs::write(&path, b"changed").unwrap();
        assert!(doc.verify_rescue(&graph).is_err());
        doc.edited(&Graph::new(), true);
        assert!(!doc.has_rescue());
    }

    fn open_workspace(store: &Store, path: &Path) -> WorkspaceSession {
        let mut workspace = WorkspaceSession::default();
        let book = CanvasBook::open(store, path).unwrap();
        workspace.open(
            WorkspaceState {
                path: path.to_owned(),
                name: "test".into(),
                memory: String::new(),
                agent: crate::app::agent_session::AgentSession {
                    convs: vec![],
                    active_conv: None,
                    conversation: None,
                    pending_entries: vec![],
                    pending_conv: None,
                    run: None,
                },
            },
            book,
        );
        workspace
    }

    #[test]
    fn draft_transfer_waits_for_durable_commit_and_preserves_replaced_drafts() {
        for replace in [false, true] {
            let data = tempfile::tempdir().unwrap();
            let folder = tempfile::tempdir().unwrap();
            let store = Store::open_at(data.path()).unwrap();
            let path = WorkspaceSession::default().target(Some(&store)).unwrap();
            let mut doc = DocumentSession::new();
            doc.bind_local(path.clone(), GraphRevision::missing());
            let graph = Graph::starter();
            let json = graph.to_json().unwrap();
            doc.mark_dirty();
            doc.flush_now(&path, &json).unwrap();
            let revision = doc.draft_revision().unwrap();
            let workspace = open_workspace(&store, folder.path());
            let book = workspace.book().unwrap();
            let handle = book.open_canvas_graph(book.active_id()).unwrap().handle;
            doc.load_canvas(
                "First".into(),
                &graph,
                Some(handle),
                Some(LocalDraftOwnership {
                    path: path.clone(),
                    revision,
                }),
            );
            let seq = doc.mark_dirty();
            doc.begin_autosave(seq, workspace.target(Some(&store)))
                .unwrap();
            doc.finish_autosave(seq, Ok(CommitOutcome::CommittedWithWarning("sync".into())))
                .unwrap();
            assert!(doc.dirty() && path.exists());
            if replace {
                std::fs::write(&path, b"newer draft").unwrap();
            }
            let target = workspace.target(Some(&store)).unwrap();
            doc.flush_now(&target, &json).unwrap();
            assert_eq!(std::fs::read_to_string(target).unwrap(), json);
            assert!(!doc.local_draft_loaded());
            assert!(doc.draft_revision().is_none());
            if replace {
                assert_eq!(std::fs::read(path).unwrap(), b"newer draft");
            } else {
                assert!(!path.exists());
            }
        }
    }

    #[test]
    fn switching_canvases_rejects_late_writes_and_crossed_targets() {
        let data = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open_at(data.path()).unwrap();
        let mut workspace = open_workspace(&store, folder.path());
        let mut book = workspace.book().unwrap().clone();
        let first = book.active_id();
        let second = book.create_canvas("Second").unwrap().id;
        let mut doc = DocumentSession::new();
        let a = Graph::starter();
        let b = Graph::new();
        let first_path = workspace.target(Some(&store)).unwrap();
        doc.load_canvas(
            "First".into(),
            &a,
            Some(book.open_canvas_graph(first).unwrap().handle),
            None,
        );
        doc.mark_dirty();
        doc.flush_now(&first_path, &a.to_json().unwrap()).unwrap();
        let worker = doc.worker_gate();
        let stale = doc.mark_dirty();
        doc.begin_autosave(stale, Ok(first_path.clone())).unwrap();
        book.select_canvas(second).unwrap();
        doc.load_canvas(
            "Second".into(),
            &b,
            Some(book.open_canvas_graph(second).unwrap().handle),
            None,
        );
        workspace.replace_book(book);
        let second_path = workspace.target(Some(&store)).unwrap();
        assert_ne!(first_path, second_path);
        let seq = doc.mark_dirty();
        doc.begin_autosave(seq, Ok(second_path.clone())).unwrap();
        assert!(matches!(
            worker
                .commit(stale, &first_path, &b.to_json().unwrap())
                .unwrap(),
            CommitOutcome::Superseded
        ));
        assert!(
            doc.finish_autosave(stale, Ok(CommitOutcome::Committed))
                .is_none()
        );
        assert!(doc.writing());
        assert!(matches!(
            worker
                .commit(seq, &first_path, &b.to_json().unwrap())
                .unwrap(),
            CommitOutcome::Conflict(_)
        ));
        doc.finish_autosave(seq, worker.commit(seq, &second_path, &b.to_json().unwrap()))
            .unwrap();
        assert!(!doc.pending());
        assert_eq!(
            std::fs::read_to_string(first_path).unwrap(),
            a.to_json().unwrap()
        );
        assert_eq!(
            std::fs::read_to_string(second_path).unwrap(),
            b.to_json().unwrap()
        );
    }
}

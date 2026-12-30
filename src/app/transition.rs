//! One interactive destination at a time. Loads may be superseded while the
//! editor stays interactive. Saving and carrying a draft are exclusive.
//! Worker IDs here never confer write authority: only DocumentSession does.
use super::workspace::WorkspaceBundle;
use super::{
    canvas_ops::CanvasOpGuard, session::AsyncGraphSaveStatus,
    state::transition_blocked_by_active_run,
};
use crate::graph::Graph;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Origin {
    pub guard: CanvasOpGuard,
    pub title: String,
}

pub(super) enum GraphReplaceTarget {
    New,
    Open { path: PathBuf, graph: Graph },
}

pub(super) enum Destination {
    Workspace(Box<WorkspaceBundle>),
    Graph(GraphReplaceTarget),
}

impl Destination {
    pub fn error_title(&self) -> &'static str {
        match self {
            Self::Workspace(_) => "Couldn't open that workspace",
            Self::Graph(_) => "Couldn't replace the current graph",
        }
    }
    fn detail(&self) -> &'static str {
        match self {
            Self::Workspace(_) => "Saving the current graph before switching workspaces…",
            Self::Graph(GraphReplaceTarget::New) => {
                "Saving the current graph before starting a new graph…"
            }
            Self::Graph(GraphReplaceTarget::Open { .. }) => {
                "Saving the current graph before opening another graph…"
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Id(u64);

enum Pending {
    Loading(Origin),
    Saving(Origin, Destination),
    Carrying(Origin, Box<WorkspaceBundle>),
}

#[derive(Default)]
pub(super) struct Coordinator {
    generation: u64,
    pending: Option<Pending>,
}

pub(super) enum Effect {
    Ignore,
    Save(Id),
    Apply(Destination),
    Retry,
    Failed(&'static str, String),
    Blocked(&'static str),
}

const RUNNING: &str = "A reply is running. Stop the reply before changing the graph or workspace.";
const CHANGED: &str =
    "The current document changed. Your edits were kept. Try opening the graph or workspace again.";

impl Coordinator {
    fn set(&mut self, pending: Pending) -> Id {
        self.generation = self.generation.wrapping_add(1);
        self.pending = Some(pending);
        Id(self.generation)
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.pending,
            Some(Pending::Saving(..) | Pending::Carrying(..))
        )
    }

    pub fn detail(&self) -> Option<&'static str> {
        match self.pending.as_ref()? {
            Pending::Loading(_) => None,
            Pending::Saving(_, target) => Some(target.detail()),
            Pending::Carrying(..) => Some("Loading your local draft for the new workspace…"),
        }
    }

    pub fn load(&mut self, origin: Origin) -> Option<Id> {
        if self.busy() {
            return None;
        }
        Some(self.set(Pending::Loading(origin)))
    }

    fn check(origin: &Origin, current: &Origin, running: bool) -> Result<(), &'static str> {
        if transition_blocked_by_active_run(running) {
            Err(RUNNING)
        } else if origin != current {
            Err(CHANGED)
        } else {
            Ok(())
        }
    }

    pub fn loaded(
        &mut self,
        id: Id,
        current: &Origin,
        running: bool,
    ) -> Option<Result<(), &'static str>> {
        if id.0 != self.generation {
            return None;
        }
        let Pending::Loading(origin) = self.pending.as_ref()? else {
            return None;
        };
        let result = Self::check(origin, current, running);
        self.pending = None;
        Some(result)
    }

    pub fn start(
        &mut self,
        target: Destination,
        origin: Origin,
        needs_save: bool,
        running: bool,
    ) -> Effect {
        if self.busy() {
            return Effect::Blocked("A document change is already in progress.");
        }
        if transition_blocked_by_active_run(running) {
            return Effect::Blocked(RUNNING);
        }
        if needs_save {
            Effect::Save(self.set(Pending::Saving(origin, target)))
        } else {
            self.cancel();
            Effect::Apply(target)
        }
    }

    pub fn saving(&self, id: Id) -> bool {
        id.0 == self.generation && matches!(self.pending, Some(Pending::Saving(..)))
    }

    pub fn saved(
        &mut self,
        id: Id,
        status: AsyncGraphSaveStatus,
        current: &Origin,
        running: bool,
    ) -> Effect {
        if !self.saving(id) {
            return Effect::Ignore;
        }
        let Some(Pending::Saving(origin, target)) = self.pending.take() else {
            unreachable!()
        };
        match status {
            AsyncGraphSaveStatus::Failed(message) => Effect::Failed(target.error_title(), message),
            AsyncGraphSaveStatus::Retry => Effect::Retry,
            AsyncGraphSaveStatus::Saved => match Self::check(&origin, current, running) {
                Ok(()) => Effect::Apply(target),
                Err(reason) => Effect::Blocked(reason),
            },
        }
    }

    pub fn carry(&mut self, origin: Origin, bundle: Box<WorkspaceBundle>) -> Id {
        debug_assert!(self.pending.is_none());
        self.set(Pending::Carrying(origin, bundle))
    }

    pub fn carried(
        &mut self,
        id: Id,
        current: &Origin,
        running: bool,
        clean: bool,
    ) -> Option<Result<Box<WorkspaceBundle>, &'static str>> {
        if id.0 != self.generation {
            return None;
        }
        let Pending::Carrying(origin, _) = self.pending.as_ref()? else {
            return None;
        };
        let result = Self::check(origin, current, running);
        let Some(Pending::Carrying(_, bundle)) = self.pending.take() else {
            unreachable!()
        };
        Some(result.and(if clean { Ok(bundle) } else { Err(CHANGED) }))
    }
}
#[cfg(test)]
mod tests {
    use super::super::workspace::load_workspace_bundle;
    use super::super::{
        canvas_ops::{GraphSaveOutcome, perform_graph_save},
        session::DocumentSession,
    };
    use super::*;
    use crate::store::Store;

    fn origin() -> Origin {
        Origin {
            guard: CanvasOpGuard {
                workspace: Some("A".into()),
                active_canvas_id: Some(uuid::Uuid::nil()),
                editor_id: 10,
                change_seq: 3,
            },
            title: "Canvas".into(),
        }
    }

    #[test]
    fn late_load_after_a_b_a_or_graph_replacement_cannot_take_new_save() {
        let mut c = Coordinator::default();
        let first = c.load(origin()).unwrap();
        let mut b = origin();
        b.guard.workspace = Some("B".into());
        c.load(b).unwrap();
        let last = c.load(origin()).unwrap();
        assert!(c.loaded(first, &origin(), false).is_none());
        assert_eq!(c.loaded(last, &origin(), false), Some(Ok(())));
        let late = c.load(origin()).unwrap();
        let Effect::Save(id) = c.start(
            Destination::Graph(GraphReplaceTarget::New),
            origin(),
            true,
            false,
        ) else {
            panic!()
        };
        assert!(c.loaded(late, &origin(), false).is_none());
        assert!(c.load(origin()).is_none());
        assert!(c.saving(id));
    }

    #[test]
    fn reselecting_current_workspace_invalidates_earlier_load() {
        let mut c = Coordinator::default();
        let id = c.load(origin()).unwrap();
        c.cancel();
        assert!(c.loaded(id, &origin(), false).is_none());
    }

    #[test]
    fn only_a_clean_current_draft_read_can_install_the_saved_destination() {
        let data = tempfile::tempdir().unwrap();
        let store = Store::open_at(data.path()).unwrap();
        let mut c = Coordinator::default();
        for (clean, running) in [(false, false), (true, true), (true, false)] {
            let folder = tempfile::tempdir().unwrap();
            let bundle = load_workspace_bundle(&store, folder.path()).unwrap();
            let target = Destination::Workspace(Box::new(bundle));
            let Effect::Save(save) = c.start(target, origin(), true, false) else {
                panic!()
            };
            let Effect::Apply(Destination::Workspace(bundle)) =
                c.saved(save, AsyncGraphSaveStatus::Saved, &origin(), false)
            else {
                panic!()
            };
            let read = c.carry(origin(), bundle);
            assert!(c.busy());
            assert!(c.carried(save, &origin(), false, true).is_none());
            let result = c.carried(read, &origin(), running, clean).unwrap();
            if clean && !running {
                assert_eq!(
                    result.unwrap().canonical,
                    folder.path().canonicalize().unwrap()
                );
            } else {
                assert!(result.is_err());
            }
            assert!(!c.busy());
            assert!(c.carried(read, &origin(), false, true).is_none());
        }
    }

    #[test]
    fn edits_and_replaced_editors_during_loading_keep_the_source() {
        let mut c = Coordinator::default();
        for change in 0..4 {
            let id = c.load(origin()).unwrap();
            let mut current = origin();
            match change {
                0 => current.guard.change_seq += 1,
                1 => current.guard.editor_id += 1,
                2 => current.guard.active_canvas_id = None,
                _ => current.title.push('!'),
            }
            assert!(matches!(c.loaded(id, &current, false), Some(Err(_))));
        }
    }

    #[test]
    fn active_run_blocks_loading_clean_replacement_and_save_completion() {
        let mut c = Coordinator::default();
        let id = c.load(origin()).unwrap();
        assert!(matches!(c.loaded(id, &origin(), true), Some(Err(_))));
        let new = || Destination::Graph(GraphReplaceTarget::New);
        assert!(matches!(
            c.start(new(), origin(), false, true),
            Effect::Blocked(_)
        ));
        let Effect::Save(id) = c.start(new(), origin(), true, false) else {
            panic!()
        };
        assert!(matches!(
            c.saved(id, AsyncGraphSaveStatus::Saved, &origin(), true),
            Effect::Blocked(_)
        ));
        assert!(c.detail().is_none());
    }

    #[test]
    fn close_during_save_settles_only_the_cancelled_write_even_if_close_fails() {
        let mut c = Coordinator::default();
        let mut doc = DocumentSession::new();
        doc.mark_dirty();
        let job = doc
            .begin_flush(false, Ok("draft".into()), &Graph::new())
            .unwrap()
            .unwrap();
        let Effect::Save(id) = c.start(
            Destination::Graph(GraphReplaceTarget::New),
            origin(),
            true,
            false,
        ) else {
            panic!()
        };
        c.cancel();
        assert!(!c.saving(id));
        doc.mark_dirty();
        assert!(matches!(
            doc.settle_cancelled(job.save_seq, job.change_seq, GraphSaveOutcome::Committed),
            Some(AsyncGraphSaveStatus::Retry)
        ));
        assert!(doc.dirty() && !doc.writing());
        assert!(matches!(
            c.saved(id, AsyncGraphSaveStatus::Saved, &origin(), false),
            Effect::Ignore
        ));
    }

    #[test]
    fn external_conflict_drops_workspace_destination_and_keeps_edits_retryable() {
        let data = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open_at(data.path()).unwrap();
        let bundle = load_workspace_bundle(&store, folder.path()).unwrap();
        let mut c = Coordinator::default();
        let mut doc = DocumentSession::new();
        let source = tempfile::tempdir().unwrap();
        let initial = load_workspace_bundle(&store, source.path()).unwrap();
        let path = initial.graph_handle.path().to_owned();
        doc.load_canvas(
            "Source".into(),
            &initial.graph,
            Some(initial.graph_handle),
            None,
        );
        doc.mark_dirty();
        let job = doc
            .begin_flush(false, Ok(path.clone()), &Graph::new())
            .unwrap()
            .unwrap();
        let Effect::Save(id) = c.start(
            Destination::Workspace(Box::new(bundle)),
            origin(),
            true,
            false,
        ) else {
            panic!()
        };
        let remote = Graph::starter().to_json().unwrap();
        std::fs::write(&path, &remote).unwrap();
        let outcome = perform_graph_save(&doc.worker_gate(), job.save_seq, &path, &job.graph);
        assert!(matches!(outcome, GraphSaveOutcome::Conflict(_)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), remote);
        let result = doc.finish_flush(job.save_seq, job.change_seq, outcome);
        assert!(matches!(
            c.saved(id, result.status, &origin(), false),
            Effect::Failed(_, _)
        ));
        assert!(c.detail().is_none());
        assert!(doc.dirty() && !doc.writing() && doc.error().is_some());
        assert!(
            doc.begin_flush(false, Ok(path), &Graph::new())
                .unwrap()
                .is_some()
        );
    }
}

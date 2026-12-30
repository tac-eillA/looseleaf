//! Workspace loading, installation and UI effects for document transitions.
use super::{
    LooseleafApp,
    canvas_ops::{CanvasOpGuard, perform_graph_save},
    persist,
    session::AsyncGraphSaveStatus,
    state::*,
    transition::{Destination, Effect, GraphReplaceTarget, Id, Origin},
    ui::{self, LooseleafStyled as _},
};
use crate::{
    graph::Graph,
    skin,
    store::{ConversationId, ConversationSummary, Store},
};
use gpui::*;
use looseleaf::canvases::{CanvasBook, CanvasGraph, GraphRevision, LoadedCanvasGraph};
use looseleaf::design as d;
use std::path::{Path, PathBuf};

impl LooseleafApp {
    // -- Workspace selection & switching -----------------------------------

    pub(super) fn toggle_workspace_menu(&mut self, cx: &mut Context<Self>) {
        if self.is_dictating() {
            self.info("Close Dictate before switching workspaces.", cx);
            return;
        }
        if self.is_selecting() {
            self.info("Close the captured region before switching workspaces.", cx);
            return;
        }
        if self.is_action_busy() {
            self.info("Close the action before switching workspaces.", cx);
            return;
        }
        if self.is_running() {
            self.info("Stop the current reply before switching workspaces.", cx);
            return;
        }
        if self.modal.is_some() {
            return;
        }
        self.workspace_menu_open = !self.workspace_menu_open;
        cx.notify();
    }

    /// Choose a workspace with a non-blocking native folder picker. Loading the
    /// workspace (graph, chats, memory) happens on a background thread.
    pub(super) fn choose_workspace_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rail_dialog_open(cx) {
            self.info(
                "Close the open canvas or action dialog before switching workspaces.",
                cx,
            );
            return;
        }
        if self.is_dictating() {
            self.info("Close Dictate before switching workspaces.", cx);
            return;
        }
        if self.is_selecting() {
            self.info("Close the captured region before switching workspaces.", cx);
            return;
        }
        if self.is_action_busy() {
            self.info("Close the action before switching workspaces.", cx);
            return;
        }
        if self.is_running() {
            self.info("Stop the current reply before switching workspaces.", cx);
            return;
        }
        if self.modal.is_some() {
            return;
        }
        self.close_workspace_menu_with_focus(window, cx);
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Choose a trusted workspace folder for looseleaf");
        cx.spawn_in(window, async move |weak, cx| {
            let Some(folder) = dialog.pick_folder().await else {
                return;
            };
            let path = folder.path().to_path_buf();
            let _ = weak.update_in(cx, |app, window, cx| {
                app.begin_open_workspace(path, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn choose_recent_workspace(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rail_dialog_open(cx) {
            self.info(
                "Close the open canvas or action dialog before switching workspaces.",
                cx,
            );
            return;
        }
        if self.is_dictating() {
            self.info("Close Dictate before switching workspaces.", cx);
            return;
        }
        if self.is_selecting() {
            self.info("Close the captured region before switching workspaces.", cx);
            return;
        }
        if self.is_action_busy() {
            self.info("Close the action before switching workspaces.", cx);
            return;
        }
        if self.is_running() {
            self.info("Stop the current reply before switching workspaces.", cx);
            return;
        }
        if self.modal.is_some() {
            return;
        }
        self.close_workspace_menu_with_focus(window, cx);
        self.begin_open_workspace(path, window, cx);
    }

    /// Validate `path`, skip no-op reselection, then load the workspace bundle
    /// off the UI thread before switching.
    pub(super) fn begin_open_workspace(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rail_dialog_open(cx) {
            self.info(
                "Close the open canvas or action dialog before switching workspaces.",
                cx,
            );
            return;
        }
        if self.is_dictating() {
            self.info("Close Dictate before switching workspaces.", cx);
            return;
        }
        if self.is_selecting() {
            self.info("Close the captured region before switching workspaces.", cx);
            return;
        }
        if self.is_action_busy() {
            self.info("Close the action before switching workspaces.", cx);
            return;
        }
        if self.is_running() {
            self.info("Stop the current reply before switching workspaces.", cx);
            return;
        }
        if self.modal.is_some() {
            return;
        }
        if self.is_transition_busy() {
            self.info(
                "A workspace change is still in progress — try again in a moment.",
                cx,
            );
            return;
        }
        if self.chat_jobs.chat_nav_pending.is_some() {
            self.info(
                "A chat change is still in progress — try again in a moment.",
                cx,
            );
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let display_path = path.clone();
        match persist::validate_workspace_folder(&path) {
            Ok(canonical) => {
                if self
                    .workspace
                    .active()
                    .is_some_and(|ws| ws.path == canonical)
                {
                    self.transitions.cancel();
                    self.persist_prefs_best_effort(cx);
                    self.info(
                        format!(
                            "Already working in “{}”.",
                            persist::workspace_display_name(&canonical)
                        ),
                        cx,
                    );
                    cx.notify();
                    return;
                }
            }
            Err(err) => {
                self.show_message(
                    window,
                    "Couldn't open that workspace",
                    format!("{err:#}"),
                    cx,
                );
                return;
            }
        }
        let Some(load_seq) = self.transitions.load(self.transition_origin()) else {
            return;
        };
        self.info(
            format!(
                "Opening “{}”…",
                persist::workspace_display_name(&display_path)
            ),
            cx,
        );
        cx.spawn_in(window, async move |weak, cx| {
            let loaded = cx
                .background_spawn(async move { load_workspace_bundle(&store, &path) })
                .await;
            let _ = weak.update_in(cx, |app, window, cx| {
                app.on_workspace_loaded(load_seq, loaded, window, cx)
            });
        })
        .detach();
    }

    fn on_workspace_loaded(
        &mut self,
        load_seq: Id,
        loaded: Result<WorkspaceBundle, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(result) =
            self.transitions
                .loaded(load_seq, &self.transition_origin(), self.is_running())
        else {
            return;
        };
        if let Err(message) = result {
            self.error(message, cx);
            return;
        }
        if let Err(message) = self
            .check_transition_view(cx)
            .and_then(|_| self.check_workspace_open_allowed(cx))
        {
            self.error(message, cx);
            return;
        }
        let result = loaded.and_then(|bundle| {
            if self.workspace.active().is_some_and(|ws| ws.path == bundle.canonical) {
                self.persist_prefs_best_effort(cx);
                return Ok(());
            }
            self.flush_pending(cx).map_err(|err| format!("The latest reply in the current chat couldn't be saved, so Looseleaf kept the current workspace open.\n\n{err}"))?;
            self.begin_transition(Destination::Workspace(Box::new(bundle)), window, cx);
            Ok(())
        });
        if let Err(message) = result {
            self.show_message(window, "Couldn't open that workspace", message, cx);
        }
    }

    /// Synchronous load-and-switch used at startup (before the window is interactive).
    pub(super) fn open_workspace_internal(
        &mut self,
        path: &Path,
        from_startup: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(store) = self.store.clone() else {
            return Err(
                "Local storage is unavailable, so a workspace can't be opened.".to_string(),
            );
        };
        let bundle = load_workspace_bundle(&store, path)?;
        // Startup is non-interactive; close/startup durability may remain
        // synchronous. Interactive switches use the async transition below.
        self.flush_before_workspace_switch_sync(cx)?;
        let (carried_draft, notice) = if bundle.draft_carry_eligible {
            match self.local_draft_carry_source() {
                Some((draft_path, expected)) => {
                    let loaded = load_local_draft_for_carry_path(&draft_path, &expected);
                    self.finish_local_draft_carry_load(loaded)
                }
                None => (None, None),
            }
        } else {
            (None, None)
        };
        self.finish_open_workspace(bundle, from_startup, carried_draft, window, cx)?;
        if let Some(notice) = notice {
            self.set_banner(BannerKind::Error, notice, cx);
        }
        Ok(())
    }

    /// The exact local draft revision this gate owns, retained while another
    /// workspace is active so a lingering pre-workspace draft can still be
    /// carried only if its locked bytes are unchanged.
    fn local_draft_carry_source(&self) -> Option<(PathBuf, GraphRevision)> {
        let revision = self.document.draft_revision()?;
        let path = self.local_draft_path()?;
        Some((path, revision))
    }

    /// Translate a locked draft-carry read into an adoptable snapshot or a
    /// visible notice. A changed draft is never adopted or deleted.
    fn finish_local_draft_carry_load(
        &mut self,
        loaded: LocalDraftCarryLoad,
    ) -> (Option<CarriedDraft>, Option<String>) {
        match loaded {
            LocalDraftCarryLoad::Ready(draft) => (Some(draft), None),
            LocalDraftCarryLoad::Changed { expected } => {
                self.document.forget_draft(&expected);
                (
                    None,
                    Some(
                        "Your local draft was changed by another Looseleaf window or process while this workspace was opening, so it was not carried. The newer local draft was left untouched."
                            .to_string(),
                    ),
                )
            }
            LocalDraftCarryLoad::Failed { message } => (
                None,
                Some(format!(
                    "Your local draft couldn't be loaded for this workspace ({message}). It was left untouched and the workspace was opened without it."
                )),
            ),
            LocalDraftCarryLoad::NotCarryable => (None, None),
        }
    }

    fn transition_origin(&self) -> Origin {
        Origin {
            guard: CanvasOpGuard {
                workspace: self.workspace.active().map(|ws| ws.path.clone()),
                active_canvas_id: self.workspace.book().map(|book| book.active_id()),
                editor_id: self.editor.entity_id().as_u64(),
                change_seq: self.document.revision(),
            },
            title: self.document.title().to_owned(),
        }
    }

    fn check_transition_view(&self, cx: &App) -> Result<(), String> {
        if self.modal.is_some()
            || self.picker.is_some()
            || self.view == MainView::Picker
            || self.is_dictating()
            || self.is_selecting()
            || self.is_action_busy()
            || self.rail_dialog_open(cx)
            || self.canvas_op.is_some()
        {
            return Err("Another view, dialog or canvas operation became active. The current document was kept. Try again when it closes.".into());
        }
        Ok(())
    }

    pub(super) fn begin_graph_replacement(
        &mut self,
        target: GraphReplaceTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_transition(Destination::Graph(target), window, cx);
    }

    fn begin_transition(
        &mut self,
        target: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let effect = self.transitions.start(
            target,
            self.transition_origin(),
            self.document.pending(),
            self.is_running(),
        );
        self.execute_transition(effect, window, cx);
    }

    fn execute_transition(&mut self, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        match effect {
            Effect::Ignore => return,
            Effect::Save(id) => {
                let job = match self.begin_async_graph_flush(cx) {
                    Ok(Some(job)) => job,
                    Ok(None) => {
                        return self.transition_saved(id, AsyncGraphSaveStatus::Saved, window, cx);
                    }
                    Err(message) => {
                        return self.transition_saved(
                            id,
                            AsyncGraphSaveStatus::Failed(message),
                            window,
                            cx,
                        );
                    }
                };
                self.show_transition_progress(window, cx);
                let gate = self.document.worker_gate();
                let save_seq = job.save_seq;
                let revision = job.change_seq;
                cx.spawn_in(window, async move |weak, cx| {
                    let outcome = cx
                        .background_spawn(async move {
                            perform_graph_save(gate.as_ref(), save_seq, &job.path, &job.graph)
                        })
                        .await;
                    let _ = weak.update_in(cx, |app, window, cx| {
                        if !app.transitions.saving(id) {
                            app.settle_cancelled_transition_save(save_seq, revision, outcome, cx);
                            return;
                        }
                        let status =
                            app.apply_async_graph_save_outcome(save_seq, revision, outcome, cx);
                        app.transition_saved(id, status, window, cx);
                    });
                })
                .detach();
            }
            Effect::Apply(target) => {
                let title = target.error_title();
                if let Err(message) = self.check_transition_view(cx) {
                    self.error(message, cx);
                } else if let Err(message) = self.apply_transition(target, window, cx) {
                    self.show_message(window, title, message, cx);
                }
            }
            Effect::Retry => {
                self.ensure_autosave_scheduled(cx);
                self.info(
                    "The graph changed during the save. Your edits were kept. Try again.",
                    cx,
                );
                self.focus_handle.focus(window);
            }
            Effect::Blocked(reason) => self.info(reason, cx),
            Effect::Failed(title, message) => self.show_message(
                window,
                title,
                format!("The current graph couldn't be saved, so it was left open.\n\n{message}"),
                cx,
            ),
        }
        cx.notify();
    }

    fn show_transition_progress(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace_menu_open = false;
        self.focus_handle.focus(window);
        if let Some(detail) = self.transitions.detail() {
            self.info(detail, cx);
        }
    }

    fn transition_saved(
        &mut self,
        id: Id,
        status: AsyncGraphSaveStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let effect =
            self.transitions
                .saved(id, status, &self.transition_origin(), self.is_running());
        self.execute_transition(effect, window, cx);
    }

    fn apply_transition(
        &mut self,
        target: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let bundle = match target {
            Destination::Graph(graph) => {
                return self.apply_graph_replacement_now(graph, window, cx);
            }
            Destination::Workspace(bundle) => bundle,
        };
        self.check_workspace_open_allowed(cx)?;
        // A successful save may have retired a carried draft. Only now is it
        // safe to freeze the revision for a locked read.
        let carry = self
            .local_draft_carry_source()
            .filter(|_| bundle.draft_carry_eligible);
        let Some((path, expected)) = carry else {
            return self.finish_open_workspace(*bundle, false, None, window, cx);
        };
        let id = self.transitions.carry(self.transition_origin(), bundle);
        self.show_transition_progress(window, cx);
        cx.spawn_in(window, async move |weak, cx| {
            let draft = cx
                .background_spawn(async move { load_local_draft_for_carry_path(&path, &expected) })
                .await;
            let _ = weak.update_in(cx, |app, window, cx| {
                let Some(result) = app.transitions.carried(
                    id,
                    &app.transition_origin(),
                    app.is_running(),
                    !app.document.pending(),
                ) else {
                    return;
                };
                let result = result.map_err(str::to_owned).and_then(|bundle| {
                    app.check_transition_view(cx)?;
                    app.check_workspace_open_allowed(cx)?;
                    let (carried, notice) = app.finish_local_draft_carry_load(draft);
                    app.finish_open_workspace(*bundle, false, carried, window, cx)?;
                    if let Some(notice) = notice {
                        app.error(notice, cx);
                    }
                    Ok(())
                });
                if let Err(message) = result {
                    app.error(message, cx);
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    fn check_workspace_open_allowed(&self, cx: &App) -> Result<(), String> {
        if transition_blocked_by_active_run(self.is_running()) {
            return Err(
                "A reply is still running, so the workspace was not switched. Stop the reply, then choose the workspace again."
                    .to_string(),
            );
        }
        if self.is_dictating() {
            return Err("Close Dictate before switching workspaces.".to_string());
        }
        if self.is_selecting() {
            return Err("Close the captured region before switching workspaces.".to_string());
        }
        if self.is_action_busy() {
            return Err("Close the action before switching workspaces.".to_string());
        }
        if self.rail_dialog_open(cx) {
            return Err(
                "Close the open canvas or action dialog before switching workspaces.".to_string(),
            );
        }
        if self.chat_jobs.chat_nav_pending.is_some() {
            return Err(
                "A chat change is still in progress, so the workspace wasn't switched. Try again in a moment."
                    .to_string(),
            );
        }
        if self.memory_save.is_some() {
            return Err(
                "Workspace memory is still being saved, so the workspace wasn't switched. Try again in a moment."
                    .to_string(),
            );
        }
        if self.is_canvas_op_busy() {
            return Err(
                "Wait for the current canvas operation to finish before switching workspaces."
                    .to_string(),
            );
        }
        Ok(())
    }

    /// Non-interactive startup flush. Interactive workspace switches use
    /// `begin_transition` so serialising/hashing/fsync never
    /// run on the GPUI thread.
    fn flush_before_workspace_switch_sync(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        // Never switch away from unsaved chat output or graph edits.
        if let Err(err) = self.flush_pending(cx) {
            return Err(format!(
                "The latest reply in the current chat couldn't be saved, so Looseleaf kept the current workspace open.\n\n{err}"
            ));
        }
        if self.workspace.active().is_some() {
            if let Err(message) = self.flush_graph(cx) {
                return Err(format!(
                    "The current workspace graph couldn't be autosaved, so Looseleaf kept it open.\n\n{message}"
                ));
            }
        } else if let Err(message) = self.flush_graph(cx) {
            // No workspace yet: make sure the local draft on disk is current so
            // it can be carried into an empty workspace without losing edits.
            return Err(format!(
                "Your local draft couldn't be saved, so Looseleaf left everything as it was.\n\n{message}"
            ));
        }
        Ok(())
    }

    /// Switch to a fully loaded workspace. Nothing fallible happens after the
    /// current state is replaced.
    fn finish_open_workspace(
        &mut self,
        bundle: WorkspaceBundle,
        from_startup: bool,
        carried_draft: Option<CarriedDraft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.check_workspace_open_allowed(cx)?;
        let previous_path = self.workspace.active().map(|ws| ws.path.clone());
        if previous_path.as_ref() == Some(&bundle.canonical) {
            self.persist_prefs_best_effort(cx);
            return Ok(());
        }

        // Remember (or restore) unsent composer text per workspace so switching
        // never discards a draft.
        if let Some(previous) = previous_path.as_ref() {
            let draft = self.prompt_input.read(cx).value().to_string();
            if draft.is_empty() {
                self.chat_jobs.composer_drafts.remove(previous);
            } else {
                self.chat_jobs
                    .composer_drafts
                    .insert(previous.clone(), draft);
            }
        }
        let restored_draft = self
            .chat_jobs
            .composer_drafts
            .get(&bundle.canonical)
            .cloned()
            .unwrap_or_default();

        // Carry a pre-workspace local draft only into a genuinely untouched
        // workspace (single legacy canvas with no saved graph or workspace
        // content). In particular, an absent legacy graph on a multi-canvas
        // workspace must not adopt a lingering draft.
        let draft_file_exists = self.local_draft_path().is_some_and(|path| path.exists());
        let draft_candidate = if bundle.draft_carry_eligible {
            carried_draft
        } else {
            None
        };
        let carried_ownership = draft_candidate
            .as_ref()
            .map(|carried| carried.ownership.clone());
        let carried_draft = draft_candidate.is_some();
        let graph = draft_candidate
            .map(|carried| carried.graph)
            .unwrap_or(bundle.graph);
        let graph_loaded = bundle.graph_loaded && !carried_draft;
        let WorkspaceBundle {
            canonical,
            memory,
            convs,
            active_id,
            conversation,
            book,
            graph_handle,
            chat_warning,
            ..
        } = bundle;
        let active_canvas_name = book.active().name.clone();

        let project_settings_error = bundle.project_settings.is_err();
        self.project_settings = bundle.project_settings.unwrap_or_default();
        // A workspace load may finish while a utility page is open. Drop its
        // pending reads and draft fields together with the old document.
        if self.hub == Some(super::Hub::Projects) {
            self.hub = None;
        }
        self.projects = Default::default();
        self.install_editor(graph, window, cx);
        self.document.load_canvas(
            active_canvas_name,
            self.editor.read(cx).graph(),
            Some(graph_handle),
            carried_ownership,
        );
        let display_name = persist::workspace_display_name(&canonical);
        self.chat_jobs.invalidate_chat_navigation();
        debug_assert!(
            self.active_run().is_none(),
            "an active reply must block workspace replacement instead of being dropped"
        );
        self.workspace.open(
            WorkspaceState {
                path: canonical.clone(),
                name: display_name.clone(),
                memory,
                agent: crate::app::agent_session::AgentSession {
                    convs,
                    active_conv: Some(active_id),
                    conversation: Some(conversation),
                    pending_entries: Vec::new(),
                    pending_conv: None,
                    run: None,
                },
            },
            book,
        );
        if carried_draft {
            // Adopt the draft into this workspace; the draft file is removed
            // only after this autosave commits.
            self.mark_graph_changed(0, cx);
        }

        self.expanded.clear();
        self.workspace_menu_open = false;
        self.action_after_picker = None;
        self.install_rail_for_active(window, cx);
        self.sync_rail(cx);
        // Build authorization never carries over into another workspace.
        self.composer_mode = ComposerMode::Ask;

        self.chat_render.scroll_transcript_to_bottom();

        let input = self.prompt_input.clone();
        input.update(cx, |input, cx| input.set_value(restored_draft, window, cx));

        persist::remember_workspace(&mut self.recents, &canonical);
        if let Some(store) = self.store.as_ref() {
            persist::save_recents(store, &self.recents);
        }
        self.persist_prefs_best_effort(cx);

        if self.view == MainView::Tab(Tab::Chat) {
            self.focus_prompt(window, cx);
        } else if self.view != MainView::Picker {
            self.focus_handle.focus(window);
        }
        if !from_startup {
            if carried_draft {
                self.success(
                    format!(
                        "Workspace ready: {display_name} · your local draft was carried in and is being autosaved here"
                    ),
                    cx,
                );
            } else if graph_loaded {
                if draft_file_exists {
                    self.success(
                        format!(
                            "Workspace ready: {display_name} · saved graph restored. Your pre-workspace local draft is kept separately for a folder without a graph."
                        ),
                        cx,
                    );
                } else {
                    self.success(
                        format!("Workspace ready: {display_name} · last graph restored"),
                        cx,
                    );
                }
            } else {
                self.info(
                    format!("Workspace ready: {display_name} · starting with the starter graph"),
                    cx,
                );
            }
        }
        if project_settings_error {
            self.error("Project settings could not be read. Profile variables are unavailable. Check project.json before saving settings.",cx);
        }
        if let Some(warning) = chat_warning {
            self.error(
                format!(
                    "The first chat for “{display_name}” was created, but the folder couldn't be synced: {warning}. It is already committed; do not retry creating it."
                ),
                cx,
            );
        }
        cx.notify();
        Ok(())
    }

    pub(super) fn is_transition_busy(&self) -> bool {
        self.transitions.busy()
    }

    pub(super) fn cancel_pending_transitions(&mut self) {
        self.transitions.cancel();
    }

    pub(super) fn render_transition_busy_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let detail = self.transitions.detail()?;
        Some(
            div()
                .id("transition-busy")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(ui::color_a(0x040608, 0.72))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .px(px(18.))
                        .py(px(14.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(d::RADIUS_MODAL))
                        .bg(ui::color(d::OVERLAY))
                        .border_1()
                        .border_color(ui::color(0x343B4A))
                        .shadow(vec![BoxShadow {
                            color: ui::color_a(0x000000, 0.48),
                            offset: point(px(0.), px(18.)),
                            blur_radius: px(48.),
                            spread_radius: px(0.),
                        }])
                        .child(skin::led(d::ACCENT))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .ui_font(cx)
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(ui::color(d::TEXT))
                                        .child(detail),
                                )
                                .child(
                                    div()
                                        .ui_font(cx)
                                        .text_size(px(11.))
                                        .text_color(ui::color(d::SECONDARY))
                                        .child("Writing the current graph safely on a background worker."),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
/// Outcome of a locked local-draft read for carry into an untouched workspace.
enum LocalDraftCarryLoad {
    Ready(CarriedDraft),
    /// Another window/process wrote a newer draft after this carry launched.
    Changed {
        expected: GraphRevision,
    },
    /// Missing, pristine or otherwise not adoptable; the file is untouched.
    NotCarryable,
    Failed {
        message: String,
    },
}

/// Worker-side local-draft read for an untouched workspace. The local-draft
/// lock is held while comparing the exact frozen revision and copying bytes,
/// so a draft written by another process after launch is never adopted.
fn load_local_draft_for_carry_path(path: &Path, expected: &GraphRevision) -> LocalDraftCarryLoad {
    match persist::read_local_draft_if_revision(path, expected) {
        Ok(persist::LocalDraftLookup::Match { bytes, revision }) => {
            let graph = match std::str::from_utf8(&bytes)
                .map_err(|err| anyhow::anyhow!("invalid UTF-8 ({err})"))
                .and_then(Graph::from_json)
            {
                Ok(graph) => graph,
                Err(err) => {
                    return LocalDraftCarryLoad::Failed {
                        message: format!("{err:#}"),
                    };
                }
            };
            if super::session::graph_is_pristine(&graph) {
                return LocalDraftCarryLoad::NotCarryable;
            }
            LocalDraftCarryLoad::Ready(CarriedDraft {
                graph,
                ownership: LocalDraftOwnership {
                    path: path.to_path_buf(),
                    revision,
                },
            })
        }
        Ok(persist::LocalDraftLookup::Changed { .. }) => LocalDraftCarryLoad::Changed {
            expected: expected.clone(),
        },
        Ok(persist::LocalDraftLookup::Missing) => LocalDraftCarryLoad::NotCarryable,
        Err(err) => LocalDraftCarryLoad::Failed {
            message: format!("{err:#}"),
        },
    }
}

/// Everything loaded from disk for a workspace switch. Building this bundle
/// never mutates the visible app state, and it contains only `Send` types so it
/// can be produced on a background thread.
pub(super) struct WorkspaceBundle {
    pub project_settings: anyhow::Result<looseleaf::canvases::projects::ProjectSettings>,
    pub canonical: PathBuf,
    pub memory: String,
    pub graph: Graph,
    pub graph_loaded: bool,
    /// True only when this is a truly untouched workspace: a single legacy
    /// canvas with no saved graph, pinned actions, workspace memory or prior
    /// conversations. Only such a workspace may adopt a pre-workspace draft.
    pub draft_carry_eligible: bool,
    pub book: CanvasBook,
    /// Save authority for the active canvas, captured with the exact graph
    /// revision loaded by this bundle. Installed into the autosave gate only
    /// after the workspace switch flushes the previous document successfully.
    pub graph_handle: CanvasGraph,
    pub convs: Vec<ConversationSummary>,
    pub active_id: ConversationId,
    pub conversation: crate::store::Conversation,
    /// Durability warning from creating the first chat of an empty workspace.
    pub chat_warning: Option<String>,
}

pub(super) fn load_workspace_bundle(store: &Store, path: &Path) -> Result<WorkspaceBundle, String> {
    let canonical = persist::validate_workspace_folder(path).map_err(|err| format!("{err:#}"))?;
    let memory = store
        .load_memory(&canonical)
        .map_err(|err| format!("{err:#}"))?;
    let book = CanvasBook::open(store, &canonical).map_err(|err| {
        format!(
            "The canvas list for this workspace couldn't be opened:\n\n{err:#}\n\nNothing was changed. Fix or move that file, then choose the folder again."
        )
    })?;
    let legacy_path = store
        .graph_path(&canonical)
        .map_err(|err| format!("{err:#}"))?;
    let active_path = book.active_path();
    let active_is_legacy = active_path == legacy_path;
    let active_canvas_name = book.active().name.clone();
    let loaded = book.open_canvas_graph(book.active_id()).map_err(|err| {
        format!(
            "The saved graph for canvas “{active_canvas_name}” couldn't be loaded from {}:\n\n{err:#}\n\nNothing was changed. Fix or move that file, then choose the folder again.",
            active_path.display()
        )
    })?;
    let LoadedCanvasGraph {
        graph: loaded_graph,
        handle: graph_handle,
        ..
    } = loaded;
    let (graph, graph_loaded) = match loaded_graph {
        Some(graph) => (graph, true),
        None if active_is_legacy => {
            // Fresh workspace or untouched legacy starter: keep showing the
            // starter until the first edit (or local-draft carry) materializes it.
            (Graph::starter(), false)
        }
        None => {
            return Err(format!(
                "The graph file for canvas “{active_canvas_name}” is missing from {}.\n\nNothing was changed. Restore that file or remove the canvas reference, then choose the folder again.",
                active_path.display()
            ));
        }
    };
    let untouched_workspace = !graph_loaded
        && active_is_legacy
        && book.canvases().len() == 1
        && book.actions().is_empty()
        && memory.trim().is_empty();

    let mut convs = store
        .list_conversations(&canonical)
        .map_err(|err| format!("The chats for this workspace couldn't be listed:\n\n{err:#}"))?;
    let had_conversations = !convs.is_empty();
    let mut chat_warning = None;
    if convs.is_empty() {
        let name = persist::next_chat_name(&convs);
        let (created, warning) = store
            .create_conversation_with_warning(&canonical, &name)
            .map_err(|err| {
                format!("Couldn't create the first chat for this workspace:\n\n{err:#}")
            })?;
        chat_warning = warning;
        // We just created the only conversation in this formerly empty
        // workspace; use it directly so a committed durability warning cannot
        // be lost in a redundant directory re-list.
        convs = vec![ConversationSummary::from(&created)];
    }
    let active_id = convs
        .first()
        .map(|chat| chat.id)
        .ok_or_else(|| "The workspace has no chats yet.".to_string())?;
    let conversation = store
        .open_conversation(&canonical, active_id)
        .map_err(|err| format!("The most recent chat couldn't be opened:\n\n{err:#}"))?;

    Ok(WorkspaceBundle {
        project_settings: book.project_settings(),
        canonical,
        memory,
        graph,
        graph_loaded,
        draft_carry_eligible: untouched_workspace && !had_conversations,
        book,
        graph_handle,
        convs,
        active_id,
        conversation,
        chat_warning,
    })
}

#[cfg(test)]
mod workspace_transition_tests {
    use super::{LocalDraftCarryLoad, load_local_draft_for_carry_path, load_workspace_bundle};
    use crate::graph::{Graph, NodeKind};
    use crate::store::Store;
    use looseleaf::canvases::GraphRevision;

    fn revision_of(path: &std::path::Path) -> GraphRevision {
        GraphRevision::from_bytes(&std::fs::read(path).expect("read draft bytes"))
    }

    #[test]
    fn untouched_draft_carry_loads_exact_draft_without_touching_used_workspaces() {
        let data = tempfile::tempdir().expect("data dir");
        let fresh_workspace = tempfile::tempdir().expect("fresh workspace");
        let used_workspace = tempfile::tempdir().expect("used workspace");
        let store = Store::open_at(data.path()).expect("open store");
        let draft_path = store.root().join("draft-graph.json");
        let mut draft = Graph::new();
        draft
            .add_node(
                NodeKind::Function,
                "Pre-workspace edit",
                "Carry this untouched draft.",
                0.0,
                0.0,
            )
            .expect("add draft node");
        draft.save_to_path(&draft_path).expect("save local draft");
        let expected = revision_of(&draft_path);

        let fresh =
            load_workspace_bundle(&store, fresh_workspace.path()).expect("fresh workspace bundle");
        assert!(!fresh.graph_loaded);
        assert!(
            fresh.draft_carry_eligible,
            "a truly untouched workspace may adopt the local draft"
        );
        let LocalDraftCarryLoad::Ready(carried) =
            load_local_draft_for_carry_path(&draft_path, &expected)
        else {
            panic!("the background draft read returns the exact saved graph");
        };
        assert_eq!(carried.graph, draft);
        assert_eq!(carried.ownership.path, draft_path);
        assert_eq!(carried.ownership.revision, expected);

        store
            .save_memory(used_workspace.path(), "Existing workspace memory")
            .expect("save memory");
        let used =
            load_workspace_bundle(&store, used_workspace.path()).expect("used workspace bundle");
        assert!(
            !used.draft_carry_eligible,
            "a workspace with memory must not adopt the local draft"
        );
        let LocalDraftCarryLoad::Ready(carried) =
            load_local_draft_for_carry_path(&draft_path, &expected)
        else {
            panic!("a non-eligible workspace leaves the draft file untouched");
        };
        assert_eq!(carried.graph, draft);
        assert_eq!(
            std::fs::read(&draft_path).unwrap(),
            draft.to_json().unwrap().as_bytes()
        );

        Graph::starter()
            .save_to_path(&draft_path)
            .expect("save pristine draft");
        assert!(matches!(
            load_local_draft_for_carry_path(&draft_path, &revision_of(&draft_path)),
            LocalDraftCarryLoad::NotCarryable
        ));
        std::fs::remove_file(&draft_path).expect("remove draft");
        assert!(matches!(
            load_local_draft_for_carry_path(&draft_path, &expected),
            LocalDraftCarryLoad::NotCarryable
        ));
    }

    #[test]
    fn concurrent_local_draft_write_after_carry_launch_is_not_adopted_or_deleted() {
        let data = tempfile::tempdir().expect("data dir");
        let store = Store::open_at(data.path()).expect("open store");
        let draft_path = store.root().join("draft-graph.json");
        let mut v1 = Graph::new();
        v1.add_node(NodeKind::Function, "Draft v1", "A edits", 0.0, 0.0)
            .expect("v1 node");
        v1.save_to_path(&draft_path).expect("save v1 draft");
        let expected_v1 = revision_of(&draft_path);

        // Simulate A launching the carry (freezing the exact locked revision)
        // before another process B commits a newer draft to the same slot.
        let mut v2 = Graph::new();
        v2.add_node(NodeKind::Function, "Draft v2", "B edits", 0.0, 0.0)
            .expect("v2 node");
        let v2_json = v2.to_json().expect("v2 json");
        let gate_b = std::sync::Arc::new(crate::app::persist::AutosaveGate::new());
        gate_b.set_local_draft_authority(
            draft_path.clone(),
            crate::app::persist::local_draft_lock_path(&draft_path),
            expected_v1.clone(),
        );
        let seq_b = gate_b.begin();
        assert_eq!(
            gate_b
                .commit(seq_b, &draft_path, &v2_json)
                .expect("write v2"),
            crate::app::persist::CommitOutcome::Committed
        );
        assert_eq!(std::fs::read_to_string(&draft_path).unwrap(), v2_json);

        // A's locked read with the frozen v1 revision refuses to adopt B's v2.
        assert!(matches!(
            load_local_draft_for_carry_path(&draft_path, &expected_v1),
            LocalDraftCarryLoad::Changed { expected } if expected == expected_v1
        ));
        // Cleanup of A's predicted carried v1 must not delete B's v2.
        assert!(
            !crate::app::persist::remove_local_draft_if_revision(&draft_path, &expected_v1)
                .expect("cleanup check")
        );
        assert_eq!(std::fs::read_to_string(&draft_path).unwrap(), v2_json);

        // B's exact revised draft can only be carried/deleted with its own revision.
        let expected_v2 = revision_of(&draft_path);
        let LocalDraftCarryLoad::Ready(carried) =
            load_local_draft_for_carry_path(&draft_path, &expected_v2)
        else {
            panic!("v2 matches its own exact revision");
        };
        assert_eq!(carried.graph, v2);
        assert!(
            crate::app::persist::remove_local_draft_if_revision(&draft_path, &expected_v2)
                .expect("remove exact v2")
        );
        assert!(!draft_path.exists());
    }
}

//! Functions are portable, editable subgraphs. Authoring uses an isolated
//! editor so no draft event reaches the active document's autosave or history.
mod tools;
mod updates;
use super::*;
use crate::editor::{Editor, EditorEvent};
use crate::graph::Graph;
use crate::store::{FunctionInfo, SavedFunction};
use updates::{Review, selected_link};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Nodes,
    Functions,
    Draft,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Remove,
    Discard,
    Export,
}

struct Draft {
    editor: Entity<Editor>,
    _events: Subscription,
    name: Entity<InputState>,
    description: Entity<InputState>,
    original: Option<SavedFunction>,
    folder: Entity<InputState>,
    tags: Entity<InputState>,
    favorite: bool,
    tools: bool,
    test: Option<Arc<AtomicBool>>,
    output: Option<String>,
    editor_note: Option<String>,
    imported: bool,
    confirm: Option<Confirm>,
}

impl Draft {
    fn read(&self, cx: &App) -> SavedFunction {
        SavedFunction {
            name: self.name.read(cx).value().trim().to_string(),
            description: self.description.read(cx).value().to_string(),
            graph: self.editor.read(cx).graph().clone(),
            info: FunctionInfo {
                folder: self.folder.read(cx).value().trim().to_owned(),
                tags: self.tags.read(cx).value().trim().to_owned(),
                favorite: self.favorite,
                ..self
                    .original
                    .as_ref()
                    .map(|f| f.info.clone())
                    .unwrap_or_default()
            },
        }
    }

    fn dirty(&self, cx: &App) -> bool {
        let draft = self.read(cx);
        match &self.original {
            Some(old) => &draft != old,
            None => {
                !draft.name.is_empty()
                    || !draft.description.is_empty()
                    || draft.graph.node_count() > 0
                    || draft.info != FunctionInfo::default()
            }
        }
    }
}

pub(super) struct Functions {
    pub(super) page: Page,
    items: Vec<SavedFunction>,
    rows: Vec<[FocusHandle; 3]>,
    filter: Option<(Entity<InputState>, Subscription)>,
    visible: Vec<usize>,
    review: Option<Review>,
    review_focus: FocusHandle,
    detach: FocusHandle,
    test: FocusHandle,
    tools: FocusHandle,
    favorite: FocusHandle,
    draft: Option<Draft>,
    pub(super) nodes_tab: FocusHandle,
    pub(super) functions_tab: FocusHandle,
    canvas: FocusHandle,
    upstream: FocusHandle,
    import: FocusHandle,
    export: FocusHandle,
    requested: bool,
    loaded: bool,
    error: Option<String>,
}

impl Functions {
    pub(super) fn new(cx: &App) -> Self {
        let focus = || cx.focus_handle().tab_stop(true);
        Self {
            page: Page::Nodes,
            items: vec![],
            rows: vec![],
            filter: None,
            visible: vec![],
            review: None,
            review_focus: focus(),
            detach: focus(),
            test: focus(),
            tools: focus(),
            favorite: focus(),
            draft: None,
            nodes_tab: focus(),
            functions_tab: focus(),
            canvas: focus(),
            upstream: focus(),
            import: focus(),
            export: focus(),
            requested: false,
            loaded: false,
            error: None,
        }
    }

    pub(super) fn set_items(&mut self, items: Vec<SavedFunction>, cx: &App) {
        self.rows = items
            .iter()
            .map(|_| std::array::from_fn(|_| cx.focus_handle().tab_stop(true)))
            .collect();
        self.loaded = true;
        self.items = items;
        self.refilter(cx);
        self.error = None;
    }

    fn refilter(&mut self, cx: &App) {
        let query = self
            .filter
            .as_ref()
            .map(|(field, _)| field.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        self.visible = (0..self.items.len())
            .filter(|&i| {
                let f = &self.items[i];
                query.is_empty()
                    || (query == "★" && f.info.favorite)
                    || [&f.name, &f.description, &f.info.folder, &f.info.tags]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&query))
            })
            .collect();
        self.visible.sort_by_key(|&i| !self.items[i].info.favorite);
    }

    fn link_focus(&self, editor: &Editor, handles: &mut Vec<FocusHandle>) {
        if let Some(link) = selected_link(editor) {
            if self
                .items
                .iter()
                .any(|f| f.info.id == link.function && f.info.revision > link.revision)
            {
                handles.push(self.review_focus.clone());
            }
            handles.push(self.detach.clone());
        }
    }

    pub(super) fn editing(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn editor(&self) -> Option<Entity<Editor>> {
        self.draft.as_ref().map(|d| d.editor.clone())
    }
}

impl Library {
    fn page(&mut self, page: Page) {
        self.functions.page = page;
        self.functions.review = None;
        self.form = None;
        self.message = None;
        self.scroll = ScrollHandle::new();
    }

    pub(in crate::app) fn draft_focused(&self, window: &Window, cx: &App) -> bool {
        self.functions.page == Page::Draft
            && self.form.is_none()
            && self.functions.draft.as_ref().is_some_and(|draft| {
                draft
                    .editor
                    .read(cx)
                    .draft_focus()
                    .contains_focused(window, cx)
            })
    }

    pub(super) fn draft_initial(&self, cx: &App) -> FocusHandle {
        self.functions.draft.as_ref().unwrap().name.focus_handle(cx)
    }

    pub(super) fn function_focus(&self, app: &LooseleafApp, cx: &App) -> Vec<FocusHandle> {
        let state = &self.functions;
        let mut handles = vec![app.focus_modal_close.clone()];
        if self.saving {
            return handles;
        }
        if state.review.is_some() {
            handles.extend([
                app.focus_modal_cancel.clone(),
                app.focus_modal_primary.clone(),
            ]);
            return handles;
        }
        if state.page == Page::Draft {
            let draft = state.draft.as_ref().expect("function draft");
            handles.extend([
                app.focus_modal_cancel.clone(),
                draft.name.focus_handle(cx),
                draft.description.focus_handle(cx),
                state.tools.clone(),
            ]);
            if draft.tools {
                handles.extend([
                    draft.folder.focus_handle(cx),
                    draft.tags.focus_handle(cx),
                    state.favorite.clone(),
                ]);
                let editor = draft.editor.read(cx);
                if editor.graph().nodes().iter().any(|n| n.blueprint.is_some()) {
                    handles.push(state.test.clone());
                }
                state.link_focus(editor, &mut handles);
                for (i, item) in state.items.iter().enumerate() {
                    if draft.can_link(item) {
                        handles.push(state.rows[i][2].clone());
                    }
                }
            } else {
                handles.push(draft.editor.read(cx).draft_focus());
            }
            if draft.original.is_some() {
                handles.push(self.remove.clone());
            }
            if draft.confirm == Some(Confirm::Discard) {
                handles.push(app.focus_modal_aux.clone());
            }
            handles.extend([state.export.clone(), self.save.clone()]);
        } else {
            handles.extend([
                state.nodes_tab.clone(),
                state.functions_tab.clone(),
                app.focus_modal_primary.clone(),
            ]);
            let editor = app.editor.read(cx);
            if editor.graph().node_count() > 0 {
                handles.push(state.canvas.clone());
            }
            if editor.selected_node().is_some() {
                handles.push(state.upstream.clone());
            }
            handles.push(state.import.clone());
            state.link_focus(editor, &mut handles);
            if !state.items.is_empty()
                && let Some((field, _)) = &state.filter
            {
                handles.push(field.focus_handle(cx));
            }
            for &i in &state.visible {
                let [edit, copy, link] = state.rows[i].clone();
                handles.push(edit);
                if !state.items[i].info.id.is_nil() {
                    handles.push(link);
                }
                handles.push(copy);
            }
        }
        handles
    }

    pub(super) fn reveal_function(&self, focus: &FocusHandle) {
        let index = self
            .functions
            .visible
            .iter()
            .position(|&i| self.functions.rows[i].contains(focus));
        self.scroll.scroll_to_item(index.map_or(0, |i| i + 2));
    }

    pub(super) fn browser_header(
        &self,
        close: Stateful<Div>,
        cx: &mut Context<LooseleafApp>,
    ) -> Div {
        let mut head = div()
            .flex_none()
            .h(px(48.))
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(15.))
            .border_b_1()
            .border_color(rgb(d::LINE_SUBTLE));
        if self.functions.editing() {
            head = head.child(
                with_focus(
                    button(
                        "back-to-function",
                        "Back to function",
                        Some((UiIcon::ArrowLeft, false)),
                        Tone::Quiet,
                        true,
                        30.,
                    ),
                    &self.functions.nodes_tab,
                )
                .on_click(cx.listener(|app, _, w, cx| app.return_to_draft(w, cx))),
            );
        } else {
            head = head.child(caption("Library").mr(px(12.)));
            for (page, text, handle) in [
                (Page::Nodes, "Nodes", &self.functions.nodes_tab),
                (Page::Functions, "Functions", &self.functions.functions_tab),
            ] {
                let active = self.functions.page == page;
                let button = button(
                    text,
                    text,
                    None,
                    if active { Tone::Secondary } else { Tone::Quiet },
                    true,
                    29.,
                );
                head = head.child(with_focus(button, handle).on_click(cx.listener(
                    move |app, _, w, cx| {
                        if let Some(Modal::Library(lib)) = &mut app.modal {
                            if lib.saving {
                                return;
                            }
                            lib.page(page);
                            app.focus_modal_primary.focus(w);
                            if page == Page::Functions {
                                app.load_functions(w, cx);
                            }
                            cx.notify();
                        }
                    },
                )));
            }
        }
        head.child(div().flex_1()).child(close)
    }
}

enum Start {
    Empty,
    Canvas,
    Upstream,
    Saved(usize),
    Import(Box<SavedFunction>),
}

impl LooseleafApp {
    // Loading a library validates embedded images. Defer that work until
    // the Functions tab is opened, even for a quick visit to the node form.
    fn load_functions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        if lib.functions.requested {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        lib.functions.requested = true;
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find a name, folder or tag"));
        let events = cx.subscribe(
            &filter,
            |app, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change)
                    && let Some(Modal::Library(lib)) = &mut app.modal
                {
                    lib.functions.refilter(cx);
                    cx.notify();
                }
            },
        );
        lib.functions.filter = Some((filter, events));
        let id = lib.id;
        cx.spawn(async move |weak, cx| {
            let result = cx.background_spawn(async move { store.functions() }).await;
            let _ = weak.update(cx, |app, cx| {
                let Some(Modal::Library(lib)) = &mut app.modal else {
                    return;
                };
                if lib.id != id {
                    return;
                }
                match result {
                    Ok(items) => lib.functions.set_items(items, cx),
                    Err(e) => {
                        lib.functions.loaded = true;
                        lib.functions.error = Some(format!("Couldn’t load saved functions. {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_function(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        if lib.saving || lib.functions.editing() {
            return;
        }
        let editor = self.editor.read(cx);
        let graph = editor.graph();
        let mut original = None;
        let mut imported = false;
        let item = match start {
            Start::Empty => SavedFunction {
                name: String::new(),
                description: String::new(),
                graph: Graph::new(),
                info: FunctionInfo::default(),
            },
            Start::Canvas | Start::Upstream => {
                let end = if matches!(start, Start::Upstream) {
                    let Some(id) = editor.selected_node() else {
                        lib.message = Some("Select the last node in the process first.".into());
                        cx.notify();
                        return;
                    };
                    Some(id)
                } else {
                    None
                };
                let selection = match end {
                    Some(_) if editor.selected_nodes().len() > 1 => {
                        Ok(editor.selected_nodes().to_vec())
                    }
                    Some(id) => graph.function_dependencies(id),
                    None => Ok(graph.nodes().iter().map(|node| node.id).collect()),
                };
                match selection.and_then(|ids| graph.function_fragment(&ids)) {
                    Ok(graph) => SavedFunction {
                        name: end
                            .and_then(|id| graph.node(id))
                            .map(|n| n.title.clone())
                            .unwrap_or_default(),
                        description: String::new(),
                        graph,
                        info: FunctionInfo::default(),
                    },
                    Err(error) => {
                        lib.message = Some(error.to_string());
                        cx.notify();
                        return;
                    }
                }
            }
            Start::Saved(index) => {
                let Some(item) = lib.functions.items.get(index) else {
                    return;
                };
                original = Some(item.clone());
                item.clone()
            }
            Start::Import(item) => {
                imported = true;
                *item
            }
        };
        let shortcuts = editor.shortcuts.clone();
        let draft = cx.new(|cx| {
            let mut draft = Editor::function_draft(item.graph, window, cx);
            draft.shortcuts = shortcuts;
            draft
        });
        let events = cx.subscribe(&draft, |app, editor, event: &EditorEvent, cx| {
            let Some(Modal::Library(lib)) = &mut app.modal else {
                return;
            };
            if lib.functions.editor().as_ref() != Some(&editor) {
                return;
            }
            match event {
                EditorEvent::NodeLibrary(target) => {
                    let target = *target;
                    app.defer_to_window(cx, move |app, w, cx| {
                        let Some(Modal::Library(lib)) = &mut app.modal else {
                            return;
                        };
                        if lib.saving || lib.functions.editor().as_ref() != Some(&editor) {
                            return;
                        }
                        lib.page(Page::Nodes);
                        if let Some(id) = target
                            && let Some(node) = editor.read(cx).graph().node(id)
                        {
                            let template = template_from_node(node);
                            lib.form = Some(Form::new(Some(template), false, Some(id), w, cx));
                        }
                        if let Some(form) = &lib.form {
                            form.fields[0].focus_handle(cx).focus(w);
                        } else {
                            app.focus_modal_primary.focus(w);
                        }
                        cx.notify();
                    });
                }
                EditorEvent::Message(text) => {
                    if let Some(draft) = lib.functions.draft.as_mut() {
                        draft.editor_note = Some(text.clone());
                    }
                }
                EditorEvent::Changed => {
                    if let Some(draft) = lib.functions.draft.as_mut() {
                        draft.confirm = None;
                        draft.editor_note = None;
                        draft.clear_test();
                        lib.functions.review = None;
                    }
                    lib.message = None;
                }
                _ => return,
            }
            cx.notify();
        });
        let field = |value: String,
                     placeholder: &'static str,
                     cx: &mut Context<Self>,
                     window: &mut Window| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let name = field(item.name, "Function name", cx, window);
        let description = field(item.description, "Description (optional)", cx, window);
        name.focus_handle(cx).focus(window);
        lib.page(Page::Draft);
        lib.functions.draft = Some(Draft {
            editor: draft,
            _events: events,
            name,
            description,
            folder: field(item.info.folder, "Folder", cx, window),
            tags: field(item.info.tags, "Tags, separated by commas", cx, window),
            favorite: item.info.favorite,
            tools: false,
            test: None,
            output: None,
            editor_note: None,
            original,
            imported,
            confirm: None,
        });
        cx.notify();
    }

    pub(super) fn return_to_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        let Some(editor) = lib.functions.editor() else {
            return;
        };
        if lib.saving || lib.job.is_some() {
            return;
        }
        lib.page(Page::Draft);
        if let Some(draft) = &mut lib.functions.draft {
            draft.tools = false;
        }
        editor.read(cx).focus_canvas(window);
        cx.notify();
    }

    pub(in crate::app) fn leave_function(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return false;
        };
        let Some(draft) = &mut lib.functions.draft else {
            return false;
        };
        if lib.saving {
            return true;
        }
        if lib.functions.page != Page::Draft {
            if let Some(job) = lib.job.take() {
                job.store(true, Ordering::Release);
            }
            self.return_to_draft(window, cx);
            return true;
        }
        if lib.functions.review.take().is_some() {
            lib.scroll = ScrollHandle::new();
        } else if draft.tools {
            draft.tools = false;
            draft.editor.read(cx).focus_canvas(window);
        } else if draft.dirty(cx) {
            draft.confirm = if draft.confirm == Some(Confirm::Discard) {
                None
            } else {
                Some(Confirm::Discard)
            };
            lib.message = None;
        } else {
            lib.functions.draft = None;
            lib.page(Page::Functions);
            self.focus_modal_primary.focus(window);
        }
        cx.notify();
        true
    }

    fn place_function(
        &mut self,
        index: usize,
        linked: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Modal::Library(lib)) = &self.modal else {
            return;
        };
        if lib.saving {
            return;
        }
        let Some(item) = lib.functions.items.get(index) else {
            return;
        };
        let target = lib
            .functions
            .editor()
            .unwrap_or_else(|| self.editor.clone());
        let result = target.update(cx, |editor, cx| {
            if !linked {
                return editor.place_function(&item.graph.independent_copy(), w, cx);
            }
            let next =
                editor
                    .graph()
                    .insert_linked(&item.graph, item.info.id, item.info.revision)?;
            editor.commit_placement(next, w, cx);
            Ok(())
        });
        self.finish_library_placement(result, w, cx);
    }
}

impl LooseleafApp {
    fn save_function(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        let Some(draft) = &mut lib.functions.draft else {
            return;
        };
        if lib.saving {
            return;
        }
        if remove && draft.confirm != Some(Confirm::Remove) {
            draft.confirm = Some(Confirm::Remove);
            lib.message = None;
            cx.notify();
            return;
        }
        let old = draft.original.clone();
        let next = (!remove).then(|| draft.read(cx));
        let id = lib.id;
        lib.saving = true;
        lib.message = None;
        draft.confirm = None;
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_spawn(async move { store.update_function(old.as_ref(), next.as_ref()) })
                .await;
            let _ = weak.update_in(cx, |app, w, cx| {
                let Some(Modal::Library(lib)) = &mut app.modal else {
                    return;
                };
                if id != lib.id {
                    return;
                }
                lib.saving = false;
                match result {
                    Ok(items) => {
                        lib.functions.set_items(items, cx);
                        lib.functions.draft = None;
                        lib.page(Page::Functions);
                        app.focus_modal_primary.focus(w);
                    }
                    Err(e) => lib.message = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn share_function(&mut self, export: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        if lib.saving {
            return;
        }
        let guard = self.autosave_gate.save_copy_guard();
        let mut dialog = rfd::AsyncFileDialog::new().add_filter("Looseleaf function", &["json"]);
        let item = if export {
            let Some(draft) = &mut lib.functions.draft else {
                return;
            };
            if draft.confirm != Some(Confirm::Export) {
                draft.confirm = Some(Confirm::Export);
                lib.message = None;
                cx.notify();
                return;
            }
            draft.confirm = None;
            let item = draft.read(cx);
            if let Err(e) = item.validate() {
                lib.message = Some(e.to_string());
                cx.notify();
                return;
            }
            let filename = super::super::graph_tab::suggested_file_name(&item.name);
            dialog = dialog.set_title("Export function").set_file_name(filename);
            Some(item)
        } else {
            dialog = dialog.set_title("Import function");
            None
        };
        lib.saving = true;
        lib.message = None;
        let id = lib.id;
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let result = if let Some(item) = item {
                if let Some(file) = dialog.save_file().await {
                    let mut path = file.path().to_owned();
                    if path.extension().is_none() {
                        path.set_extension("json");
                    }
                    Some(
                        cx.background_spawn(async move {
                            anyhow::ensure!(
                                !guard.is_managed_path(&path),
                                "Choose an export location outside Looseleaf’s managed data folder."
                            );
                            item.save_to_path(&path).map(|_| None)
                        })
                        .await,
                    )
                } else {
                    None
                }
            } else if let Some(file) = dialog.pick_file().await {
                Some(
                    cx.background_spawn(async move {
                        SavedFunction::load_from_path(file.path()).map(Some)
                    })
                    .await,
                )
            } else {
                None
            };
            let _ = weak.update_in(cx, |app, w, cx| {
                let Some(Modal::Library(lib)) = &mut app.modal else {
                    return;
                };
                if lib.id != id {
                    return;
                }
                lib.saving = false;
                match result {
                    Some(Ok(Some(item))) => {
                        app.start_function(Start::Import(Box::new(item)), w, cx)
                    }
                    Some(Ok(None)) => app.info("Function exported.", cx),
                    Some(Err(e)) => lib.message = Some(e.to_string()),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn function_browser(
        &self,
        lib: &Library,
        mut body: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let state = &lib.functions;
        if state.review.is_some() {
            return self.review_panel(lib, body, cx);
        }
        let editor = self.editor.read(cx);
        let enabled = !lib.saving && state.loaded;
        let has_nodes = editor.graph().node_count() != 0;
        let selected = editor.selected_node().is_some();
        let actions = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap(px(7.))
            .items_center()
            .child(
                with_focus(
                    button(
                        "new-function",
                        "New function",
                        Some((UiIcon::Plus, false)),
                        Tone::Primary,
                        enabled,
                        32.,
                    ),
                    &self.focus_modal_primary,
                )
                .when(enabled, |b| {
                    b.on_click(cx.listener(|app, _, w, cx| app.start_function(Start::Empty, w, cx)))
                }),
            )
            .child(
                with_focus(
                    button(
                        "function-canvas",
                        "From canvas",
                        None,
                        Tone::Secondary,
                        enabled && has_nodes,
                        32.,
                    ),
                    &state.canvas,
                )
                .tooltip(chrome::hint(
                    "Copy all nodes and their wires. Drawing and build instructions stay here.",
                ))
                .when(enabled && has_nodes, |b| {
                    b.on_click(
                        cx.listener(|app, _, w, cx| app.start_function(Start::Canvas, w, cx)),
                    )
                }),
            )
            .when(selected, |row| {
                row.child(
                    with_focus(
                        button(
                            "function-upstream",
                            "From selection",
                            None,
                            Tone::Secondary,
                            enabled,
                            32.,
                        ),
                        &state.upstream,
                    )
                    .tooltip(chrome::hint(if editor.selected_nodes().len() > 1 {
                        "Copy just the selected nodes and their internal wires."
                    } else {
                        "Copy the selected node and every step that feeds it."
                    }))
                    .when(enabled, |b| {
                        b.on_click(
                            cx.listener(|app, _, w, cx| app.start_function(Start::Upstream, w, cx)),
                        )
                    }),
                )
            })
            .child(div().flex_1())
            .child(
                with_focus(
                    button(
                        "import-function",
                        "Import…",
                        Some((UiIcon::FolderOpen, false)),
                        Tone::Secondary,
                        enabled,
                        32.,
                    ),
                    &state.import,
                )
                .when(enabled, |b| {
                    b.on_click(cx.listener(|app, _, w, cx| app.share_function(false, w, cx)))
                }),
            );
        body = body.child(actions);
        if !state.loaded {
            return body.child(hint("Loading functions…"));
        }
        if let Some(error) = &state.error {
            return body.child(hint(error.clone()).text_color(rgb(d::DANGER)));
        }
        if let Some(row) = self.link_controls(lib, editor, cx) {
            body = body.child(row);
        }
        if state.items.is_empty() {
            return body.child(
                div()
                    .flex_1()
                    .min_h(px(148.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(9.))
                    .child(icon(UiIcon::Graph, 26., rgb(d::SECONDARY)))
                    .child(caption("Reuse a process across canvases"))
                    .child(hint(
                        "Build a function here, or copy nodes and wires from your canvas.",
                    ))
                    .child(hint(
                        "Select the last node first to capture just the steps leading to it.",
                    )),
            );
        }
        if let Some((filter, _)) = &state.filter {
            body = body.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(caption("Saved functions"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(filter).w_full().h(px(28.)).text_size(px(12.))),
                    ),
            );
        }
        if state.visible.is_empty() {
            return body.child(hint("No matching functions."));
        }
        for &i in &state.visible {
            let item = &state.items[i];
            let focus = &state.rows[i];
            let version = if item.info.id.is_nil() {
                "Save to enable links".to_owned()
            } else {
                format!("v{}", item.info.revision)
            };
            let info = [
                version,
                item.info.folder.clone(),
                item.info.tags.clone(),
                summary(&item.graph),
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            let signature = if item.description.is_empty() {
                info
            } else {
                format!("{info}   ·   {}", item.description)
            };
            let open = div()
                .id(("edit-function", i))
                .flex_1()
                .min_w_0()
                .h(px(60.))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .rounded(px(7.))
                .border_1()
                .border_color(rgb(d::LINE_SUBTLE))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(d::HOVER)))
                .child(icon(UiIcon::Graph, 17., rgb(d::SECONDARY)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            caption(if item.info.favorite {
                                format!("★ {}", item.name)
                            } else {
                                item.name.clone()
                            })
                            .w_full()
                            .truncate(),
                        )
                        .child(hint(signature.clone()).w_full().truncate()),
                )
                .child(icon(UiIcon::Pencil, 15., rgb(d::TERTIARY)))
                .tooltip(chrome::hint(signature));
            body =
                body.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(with_focus(open, &focus[0]).on_click(cx.listener(
                            move |app, _, w, cx| app.start_function(Start::Saved(i), w, cx),
                        )))
                        .when(!item.info.id.is_nil(), |row| {
                            row.child(
                                with_focus(
                                    button(
                                        ("link-function", i),
                                        "Link",
                                        None,
                                        Tone::Secondary,
                                        enabled,
                                        32.,
                                    ),
                                    &focus[2],
                                )
                                .tooltip(chrome::hint(
                                    "Place a pinned snapshot and review future updates",
                                ))
                                .when(enabled, |b| {
                                    b.on_click(cx.listener(move |app, _, w, cx| {
                                        app.place_function(i, true, w, cx)
                                    }))
                                }),
                            )
                        })
                        .child(
                            with_focus(
                                button(
                                    ("place-function", i),
                                    "Add to canvas",
                                    None,
                                    Tone::Secondary,
                                    enabled,
                                    32.,
                                ),
                                &focus[1],
                            )
                            .when(enabled, |b| {
                                b.on_click(cx.listener(move |app, _, w, cx| {
                                    app.place_function(i, false, w, cx)
                                }))
                            }),
                        ),
                );
        }
        body
    }
}

fn summary(graph: &Graph) -> String {
    let n = graph.node_count();
    let e = graph.edge_count();
    format!(
        "{n} node{} · {e} wire{}",
        if n == 1 { "" } else { "s" },
        if e == 1 { "" } else { "s" }
    )
}

impl LooseleafApp {
    pub(super) fn render_function_draft(
        &self,
        lib: &Library,
        max_w: Pixels,
        max_h: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = lib.functions.draft.as_ref().expect("function draft");
        let enabled = !lib.saving && lib.functions.review.is_none();
        let compact = max_w < px(690.);
        // On a short display use the overlay's 12 px margin on both axes.
        let max_h = if max_h < px(480.) {
            max_h + px(24.)
        } else {
            max_h
        };
        let back = with_focus(
            skin::icon_button("function-back", UiIcon::ArrowLeft, Tone::Quiet, enabled),
            &self.focus_modal_cancel,
        )
        .tooltip(chrome::hint("Back to functions"))
        .on_click(cx.listener(|app, _, w, cx| {
            app.leave_function(w, cx);
        }));
        let close = with_focus(
            skin::icon_button("function-close", UiIcon::Close, Tone::Quiet, enabled),
            &self.focus_modal_close,
        )
        .on_click(cx.listener(|app, _, w, cx| {
            app.leave_function(w, cx);
        }));
        let title = if draft.imported {
            "Review import"
        } else if draft.original.is_some() {
            "Edit function"
        } else {
            "New function"
        };
        let header = div()
            .flex_none()
            .flex()
            .h(px(46.))
            .px(px(14.))
            .gap(px(10.))
            .items_center()
            .child(back)
            .child(caption(title))
            .child(div().flex_1())
            .when(!compact, |header| {
                header.child(hint(summary(draft.editor.read(cx).graph())))
            })
            .child(
                with_focus(
                    button(
                        "draft-tools-toggle",
                        if draft.tools {
                            "Editor"
                        } else {
                            "Details & test"
                        },
                        None,
                        Tone::Secondary,
                        enabled,
                        30.,
                    ),
                    &lib.functions.tools,
                )
                .when(enabled, |b| {
                    b.on_click(cx.listener(|app, _, w, cx| {
                        if let Some(Modal::Library(lib)) = &mut app.modal
                            && let Some(draft) = &mut lib.functions.draft
                        {
                            draft.tools = !draft.tools;
                            lib.scroll = ScrollHandle::new();
                            lib.message = None;
                            draft.confirm = None;
                            if draft.tools {
                                draft.folder.focus_handle(cx).focus(w);
                            } else {
                                draft.editor.read(cx).focus_canvas(w);
                            }
                            cx.notify();
                        }
                    }))
                }),
            )
            .child(close);
        let field = |input: &Entity<InputState>| {
            div().flex_1().min_w_0().child(
                Input::new(input)
                    .w_full()
                    .h(px(34.))
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(rgb(d::LINE))
                    .bg(rgb(d::SUNKEN))
                    .disabled(!enabled),
            )
        };
        let fields = div()
            .flex_none()
            .flex()
            .gap(px(9.))
            .px(px(17.))
            .pb(px(12.))
            .border_b_1()
            .border_color(rgb(d::LINE))
            .child(field(&draft.name))
            .child(field(&draft.description));
        let surface = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .occlude()
            .when(draft.tools, |pane| {
                pane.child(self.draft_tools(lib, draft, cx))
            })
            .when(!draft.tools, |pane| pane.child(draft.editor.clone()))
            .when(lib.saving, |pane| {
                pane.child(div().absolute().inset_0().occlude())
            });
        let mut footer = modal_footer();
        if draft.original.is_some() {
            let removing = draft.confirm == Some(Confirm::Remove);
            let remove = if removing {
                button(
                    "delete-function",
                    "Remove",
                    None,
                    Tone::Destructive,
                    enabled,
                    32.,
                )
            } else {
                skin::icon_button("delete-function", UiIcon::Trash, Tone::Quiet, enabled)
            };
            footer = footer.child(
                with_focus(remove, &lib.remove)
                    .tooltip(chrome::hint("Remove saved function"))
                    .on_click(cx.listener(|app, _, w, cx| app.save_function(true, w, cx))),
            );
        }
        let discard = draft.confirm == Some(Confirm::Discard);
        footer = footer
            .when(discard, |bar| {
                bar.child(
                    with_focus(
                        button(
                            "discard-function",
                            "Discard",
                            None,
                            Tone::Destructive,
                            enabled,
                            32.,
                        ),
                        &self.focus_modal_aux,
                    )
                    .on_click(cx.listener(|app, _, w, cx| {
                        if let Some(Modal::Library(lib)) = &mut app.modal
                            && !lib.saving
                            && lib
                                .functions
                                .draft
                                .as_ref()
                                .is_some_and(|d| d.confirm == Some(Confirm::Discard))
                        {
                            lib.functions.draft = None;
                            lib.page(Page::Functions);
                            app.focus_modal_primary.focus(w);
                            cx.notify();
                        }
                    })),
                )
            })
            .child(div().flex_1().min_w_0().when(!compact && !discard, |s| {
                s.child(hint("Only this function changes when you save.").truncate())
            }))
            .child(
                with_focus(
                    button(
                        "export-function",
                        if draft.confirm == Some(Confirm::Export) {
                            "Choose file…"
                        } else {
                            "Export…"
                        },
                        None,
                        Tone::Secondary,
                        enabled,
                        32.,
                    ),
                    &lib.functions.export,
                )
                .on_click(cx.listener(|app, _, w, cx| app.share_function(true, w, cx))),
            )
            .child(
                with_focus(
                    button(
                        "save-function",
                        if lib.saving {
                            "Working…"
                        } else if draft.original.is_some() {
                            "Save changes"
                        } else {
                            "Save function"
                        },
                        None,
                        Tone::Primary,
                        enabled,
                        32.,
                    ),
                    &lib.save,
                )
                .on_click(cx.listener(|app, _, w, cx| app.save_function(false, w, cx))),
            );
        let note = match draft.confirm {
            Some(Confirm::Remove) => Some(
                "Remove this function from the library? Copies on canvases will stay in place.",
            ),
            Some(Confirm::Discard) => {
                Some("Save your changes or choose Discard to leave without saving.")
            }
            Some(Confirm::Export) => Some(
                "The file includes Lua source, input values and attached images. Check for private data before sharing.",
            ),
            None if draft.imported => Some(
                "Review the nodes, code and input values before saving. Nothing runs during import.",
            ),
            _ => None,
        };
        let frame = modal_frame(1240., max_w, max_h)
            .h(px(860.).min(max_h))
            .child(header)
            .child(fields)
            .child(surface)
            .when_some(
                lib.message
                    .as_deref()
                    .or(note)
                    .or(draft.editor_note.as_deref()),
                |frame, note| {
                    frame.child(
                        div()
                            .id("function-note")
                            .max_h(px(68.))
                            .overflow_y_scroll()
                            .flex_none()
                            .px(px(16.))
                            .py(px(9.))
                            .bg(rgb(d::SUNKEN))
                            .child(
                                hint(note.to_string())
                                    .when(lib.message.is_some(), |h| h.text_color(rgb(d::DANGER))),
                            ),
                    )
                },
            )
            .when(lib.functions.review.is_none(), |frame| frame.child(footer));
        chrome::dialog_overlay("function-overlay")
            .child(frame)
            .into_any_element()
    }
}

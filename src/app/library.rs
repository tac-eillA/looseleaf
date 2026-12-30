//! The node library is global. A placed node is a standalone, editable copy.
//! Agent calls are explicit and their replies are always reviewed in the form.
mod functions;
mod review;
use functions::{Functions, Page};
use review::Review;

use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::Scrollbar;
use looseleaf::design::{self as d, rgb};

use super::{
    LooseleafApp,
    chrome::{self, button, modal_footer, modal_frame, modal_header, with_focus},
    state::*,
};
use crate::graph::{Blueprint, NodeId};
use crate::icons::{UiIcon, icon};
use crate::reading::starter::{self, Kit};
use crate::skin::{self, Tone};
use crate::store::NodeTemplate;

fn template_from_node(n: &crate::graph::Node) -> NodeTemplate {
    NodeTemplate {
        title: n.title.clone(),
        description: n.body.clone(),
        blueprint: n.blueprint.clone().unwrap_or_else(|| Blueprint {
            inputs: vec!["value".into()],
            outputs: vec!["result".into()],
            code: String::new(),
        }),
    }
}

pub(super) fn example() -> NodeTemplate {
    let code = r#"return function(input)
    local result = math.max(input.minimum, math.min(input.maximum, input.value))
    return { result = result, changed = result ~= input.value }
end"#;
    NodeTemplate {
        title: "Clamp value".into(),
        description: "Keep a number between a minimum and maximum. Also report whether it changed."
            .into(),
        blueprint: Blueprint {
            inputs: vec!["value".into(), "minimum".into(), "maximum".into()],
            outputs: vec!["result".into(), "changed".into()],
            code: code.into(),
        },
    }
}

// Seed only fresh, unmodified examples. Reopening a placed function must
// preserve each instance's values, including fields the user cleared.
pub(super) fn example_inputs(
    node: &NodeTemplate,
    target: Option<NodeId>,
) -> Option<BTreeMap<String, String>> {
    if target.is_some() {
        return None;
    }
    if node != &example() {
        return starter::catalog()
            .into_iter()
            .find(|(template, _)| template == node)
            .map(|(_, inputs)| inputs);
    }
    Some({
        BTreeMap::from([
            ("value".into(), "15".into()),
            ("minimum".into(), "1".into()),
            ("maximum".into(), "10".into()),
        ])
    })
}

fn names(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return vec![];
    }
    text.split(',').map(|s| s.trim().to_string()).collect()
}

struct Form {
    fields: [Entity<InputState>; 5],
    initial: Option<Blueprint>,
    review: Option<Review>,
    original: Option<NodeTemplate>,
    target: Option<NodeId>,
    confirm_delete: bool,
}
impl Form {
    fn new(
        seed: Option<NodeTemplate>,
        saved: bool,
        target: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<LooseleafApp>,
    ) -> Self {
        let mut input = |placeholder: &'static str, value: String, multi: bool| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .multi_line(multi)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let values = seed
            .as_ref()
            .map(|n| {
                [
                    n.title.clone(),
                    n.description.clone(),
                    n.blueprint.inputs.join(", "),
                    n.blueprint.outputs.join(", "),
                    n.blueprint.code.clone(),
                ]
            })
            .unwrap_or_default();
        let [title, description, inputs, outputs, code] = values;
        let fields = [
            input("e.g. Convert temperature", title, false),
            input(
                "Convert Celsius to Fahrenheit and tell me if it’s below freezing.",
                description,
                true,
            ),
            input("celsius", inputs, false),
            input("fahrenheit, freezing", outputs, false),
            input("Generate code above or write a function here…", code, true),
        ];
        Self {
            fields,
            initial: seed.as_ref().map(|n| n.blueprint.clone()),
            review: None,
            original: if saved { seed } else { None },
            target,
            confirm_delete: false,
        }
    }

    fn read(&self, cx: &App) -> NodeTemplate {
        let [title, description, inputs, outputs, code] = self
            .fields
            .each_ref()
            .map(|field| field.read(cx).value().trim().to_owned());
        NodeTemplate {
            title,
            description,
            blueprint: Blueprint {
                inputs: names(&inputs),
                outputs: names(&outputs),
                code,
            },
        }
    }
}

pub(super) struct Library {
    functions: Functions,
    saved: Vec<NodeTemplate>,
    row_focus: Vec<FocusHandle>,
    workflows: [FocusHandle; 4],
    basics: Vec<NodeTemplate>,
    form: Option<Form>,
    scroll: ScrollHandle,
    message: Option<String>,
    loading: bool,
    saving: bool,
    job: Option<Arc<AtomicBool>>,
    review: FocusHandle,
    save: FocusHandle,
    remove: FocusHandle,
    model: FocusHandle,
    id: uuid::Uuid,
}
impl Drop for Library {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.store(true, Ordering::Release);
        }
    }
}

impl Library {
    fn set_nodes(&mut self, nodes: Vec<NodeTemplate>, cx: &mut Context<LooseleafApp>) {
        self.basics = std::iter::once(example())
            .chain(starter::catalog().into_iter().map(|(node, _)| node))
            .filter(|node| !nodes.contains(node))
            .collect();
        self.row_focus = (0..nodes.len() + self.basics.len())
            .map(|_| cx.focus_handle().tab_stop(true))
            .collect();
        self.saved = nodes;
        self.scroll = ScrollHandle::new();
    }
    pub(super) fn focus(&self, app: &LooseleafApp, cx: &App) -> Vec<FocusHandle> {
        if let Some(review) = self.form.as_ref().and_then(|form| form.review.as_ref()) {
            return review.focus(app, self.job.is_some(), cx);
        }
        if self.form.is_none() && self.functions.page != Page::Nodes {
            return self.function_focus(app, cx);
        }
        let mut handles = vec![app.focus_modal_close.clone()];
        if let Some(form) = &self.form {
            if !self.saving {
                if form.target.is_none() && self.job.is_none() {
                    handles.push(app.focus_modal_cancel.clone());
                }
                handles.extend(form.fields[..4].iter().map(|f| f.focus_handle(cx)));
                if self.job.is_none() {
                    handles.push(self.review.clone());
                    if !app.role_is_fixed(crate::routing::Role::Generation) {
                        handles.push(self.model.clone());
                    }
                }
                if self.job.is_some() || !app.routing_blocked() {
                    handles.push(app.focus_modal_aux.clone());
                }
                handles.push(form.fields[4].focus_handle(cx));
                if self.job.is_none() {
                    if form.original.is_some() {
                        handles.push(self.remove.clone());
                    }
                    handles.push(self.save.clone());
                    handles.push(app.focus_modal_primary.clone());
                }
            }
        } else {
            handles.push(self.functions.nodes_tab.clone());
            if !self.functions.editing() {
                handles.push(self.functions.functions_tab.clone());
            }
            handles.push(app.focus_modal_primary.clone());
            handles.extend(self.workflows.iter().cloned());
            handles.extend(self.row_focus.iter().cloned());
        }
        handles
    }
    pub(super) fn reveal_focus(&self, focus: &FocusHandle, app: &LooseleafApp, cx: &App) {
        if let Some(form) = &self.form {
            if let Some(review) = &form.review {
                review.reveal(self, focus, cx);
            } else if let Some(index) = form
                .fields
                .iter()
                .position(|f| &f.focus_handle(cx) == focus)
            {
                self.scroll.scroll_to_item([0, 1, 2, 2, 5][index]);
            } else if focus == &app.focus_modal_aux || focus == &self.model || focus == &self.review
            {
                self.scroll.scroll_to_item(4);
            }
        } else if self.functions.page == Page::Functions {
            self.reveal_function(focus);
        } else if let Some(index) = self.workflows.iter().position(|f| f == focus) {
            self.scroll.scroll_to_item(1 + index / 2);
        } else if let Some(row) = self.row_focus.iter().position(|f| f == focus) {
            let headings = 1 + usize::from(!self.saved.is_empty() && row >= self.saved.len());
            self.scroll
                .scroll_to_item(1 + self.workflows.len() / 2 + row + headings);
        } else if focus == &app.focus_modal_primary {
            self.scroll.scroll_to_item(0);
        }
    }

    pub(super) fn initial(&self, app: &LooseleafApp, cx: &App) -> FocusHandle {
        if self.form.as_ref().is_some_and(|form| form.review.is_some()) {
            return app.focus_modal_cancel.clone();
        }
        if self.functions.page == Page::Draft && self.form.is_none() {
            return self.draft_initial(cx);
        }
        self.form.as_ref().map_or_else(
            || app.focus_modal_primary.clone(),
            |f| f.fields[0].focus_handle(cx),
        )
    }
}

impl LooseleafApp {
    pub(super) fn open_library(&mut self, target: Option<NodeId>, cx: &mut Context<Self>) {
        self.defer_to_window(cx, move |app, window, cx| {
            if app.modal.is_some()
                || app.view != MainView::Tab(Tab::Graph)
                || app.rail_dialog_open(cx)
            {
                return;
            }
            let Some(store) = app.store.clone() else {
                return;
            };
            let form = target
                .and_then(|id| app.editor.read(cx).graph().node(id))
                .map(template_from_node)
                .map(|node| Form::new(Some(node), false, target, window, cx));
            let id = uuid::Uuid::new_v4();
            let library = Library {
                functions: Functions::new(cx),
                saved: vec![],
                row_focus: vec![],
                workflows: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
                basics: vec![],
                form,
                scroll: ScrollHandle::new(),
                message: None,
                loading: true,
                saving: false,
                job: None,
                review: cx.focus_handle().tab_stop(true),
                save: cx.focus_handle().tab_stop(true),
                remove: cx.focus_handle().tab_stop(true),
                model: cx.focus_handle().tab_stop(true),
                id,
            };
            library.initial(app, cx).focus(window);
            app.modal = Some(Modal::Library(Box::new(library)));
            cx.notify();
            cx.spawn(async move |weak, cx| {
                let result = cx
                    .background_spawn(async move { store.node_templates() })
                    .await;
                let _ = weak.update(cx, |app, cx| {
                    let Some(Modal::Library(lib)) = app.modal.as_mut() else {
                        return;
                    };
                    if lib.id != id {
                        return;
                    }
                    lib.loading = false;
                    match result {
                        Ok(nodes) => lib.set_nodes(nodes, cx),
                        Err(e) => {
                            lib.set_nodes(vec![], cx);
                            if lib.functions.page == Page::Nodes {
                                lib.message = Some(format!("Couldn’t load saved nodes. {e}"));
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        });
    }

    fn library_form(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = self.modal.as_mut() else {
            return;
        };
        let seed = index.and_then(|i| lib.saved.iter().chain(&lib.basics).nth(i).cloned());
        let saved = index.is_some_and(|i| i < lib.saved.len());
        let form = Form::new(seed, saved, None, window, cx);
        form.fields[0].focus_handle(cx).focus(window);
        lib.form = Some(form);
        lib.message = None;
        lib.scroll = ScrollHandle::new();
        cx.notify();
    }

    fn library_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.role_is_fixed(crate::routing::Role::Generation) {
            if let Some(Modal::Library(lib)) = self.modal.as_mut() {
                lib.message =
                    Some("Change the generation model in Settings → Model routing.".into());
                cx.notify();
            }
            return;
        }
        if !matches!(&self.modal,Some(Modal::Library(lib)) if !lib.loading && !lib.saving && lib.job.is_none())
        {
            return;
        }
        let Some(Modal::Library(lib)) = self.modal.take() else {
            return;
        };
        self.open_picker(window, cx);
        if self.view == MainView::Picker {
            self.library_after_picker = Some(lib);
        } else if self.modal.is_none() {
            self.modal = Some(Modal::Library(lib));
        }
        cx.notify();
    }

    fn generate_node(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (model, local) = self.routed(crate::routing::Role::Generation);
        let Some(Modal::Library(lib)) = self.modal.as_mut() else {
            return;
        };
        let Some(form) = lib.form.as_ref() else {
            return;
        };
        if let Some(job) = lib.job.take() {
            job.store(true, Ordering::Release);
            cx.notify();
            return;
        }
        if model.id.trim().is_empty() {
            self.library_model(window, cx);
            return;
        }
        let draft = form.read(cx);
        if let Err(e) = draft.validate_fields() {
            lib.message = Some(e.to_string());
            cx.notify();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        lib.job = Some(cancel.clone());
        lib.message = None;
        let request = draft.clone();
        let signal = cancel.clone();
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_spawn(async move {
                    crate::node_generation::generate(model, local, &request, signal)
                })
                .await;
            let _ = weak.update_in(cx, |app, window, cx| {
                let Some(Modal::Library(lib)) = app.modal.as_mut() else {
                    return;
                };
                if !lib
                    .job
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &cancel))
                {
                    return;
                }
                lib.job = None;
                let Some(form) = lib.form.as_mut() else {
                    return;
                };
                if draft != form.read(cx) {
                    lib.message = Some(
                        "The definition changed. Generate again to use the latest fields.".into(),
                    );
                } else {
                    match result {
                        Ok(proposal) => {
                            form.review = Some(Review::new(
                                Some(draft.blueprint),
                                proposal,
                                true,
                                window,
                                cx,
                            ));
                            lib.scroll = ScrollHandle::new();
                            app.focus_modal_cancel.focus(window);
                        }
                        Err(e) => lib.message = Some(e.to_string()),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn place_library_node(
        &mut self,
        node: NodeTemplate,
        target: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.library_editor();
        let result = node.check_source().and_then(|_| {
            editor.update(cx, |editor, cx| {
                editor.place_template(&node, target, example_inputs(&node, target), window, cx)
            })
        });
        self.finish_library_placement(result, window, cx);
    }

    fn library_editor(&self) -> Entity<crate::editor::Editor> {
        if let Some(Modal::Library(lib)) = &self.modal
            && let Some(editor) = lib.functions.editor()
        {
            return editor;
        }
        self.editor.clone()
    }

    fn finish_library_placement(
        &mut self,
        result: anyhow::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if result.is_ok()
            && matches!(&self.modal, Some(Modal::Library(lib)) if lib.functions.editing())
        {
            self.return_to_draft(window, cx);
            return;
        }
        match result {
            Ok(()) => {
                self.modal = None;
                self.modal_sub = None;
            }
            Err(e) => {
                if let Some(Modal::Library(lib)) = self.modal.as_mut() {
                    lib.message = Some(e.to_string());
                }
            }
        }
        cx.notify();
    }

    fn save_template(&mut self, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(Modal::Library(lib)) = self.modal.as_mut() else {
            return;
        };
        let Some(form) = lib.form.as_mut() else {
            return;
        };
        if lib.saving || lib.job.is_some() || form.review.is_some() {
            return;
        }
        if delete && !form.confirm_delete {
            form.confirm_delete = true;
            lib.message =
                Some("Remove this saved node? Copies on canvases will stay in place.".into());
            cx.notify();
            return;
        }
        let old = form.original.clone();
        let item = (!delete).then(|| form.read(cx));
        let id = lib.id;
        lib.saving = true;
        lib.message = None;
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_spawn(
                    async move { store.update_node_template(old.as_ref(), item.as_ref()) },
                )
                .await;
            let _ = weak.update_in(cx, |app, window, cx| {
                let Some(Modal::Library(lib)) = app.modal.as_mut() else {
                    return;
                };
                if lib.id != id {
                    return;
                }
                lib.saving = false;
                match result {
                    Ok(nodes) => {
                        lib.set_nodes(nodes, cx);
                        lib.form = None;
                        app.focus_modal_primary.focus(window);
                    }
                    Err(e) => lib.message = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_library(
        &self,
        lib: &Library,
        max_w: Pixels,
        max_h: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(review) = lib.form.as_ref().and_then(|form| form.review.as_ref()) {
            return self.render_review(lib, review, max_w, max_h, cx);
        }
        if lib.functions.page == Page::Draft && lib.form.is_none() {
            return self.render_function_draft(lib, max_w, max_h, cx);
        }
        let close = with_focus(
            skin::icon_button("library-close", UiIcon::Close, Tone::Quiet, true),
            &self.focus_modal_close,
        )
        .on_click(cx.listener(|app, _, window, cx| app.dismiss_modal(window, cx)));
        let mut body = div()
            .id("library-scroll")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(20.))
            .overflow_y_scroll()
            .track_scroll(&lib.scroll);
        let mut footer = modal_footer().bg(rgb(d::PANEL));
        let title;
        let height;
        if let Some(form) = &lib.form {
            title = if form.target.is_some() {
                "Custom function"
            } else if form.original.is_some() {
                "Saved node"
            } else {
                "New node"
            };
            height = 664.;
            let busy = lib.job.is_some() || lib.saving;
            let field = |index: usize, label: &'static str, h: f32| {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(caption(label))
                    .child(
                        Input::new(&form.fields[index])
                            .w_full()
                            .h(px(h))
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .px(px(9.))
                            .py(px(6.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(rgb(d::LINE))
                            .bg(rgb(d::SUNKEN))
                            .disabled(lib.saving),
                    )
            };
            let review = with_focus(
                button(
                    "review-node",
                    "Review & test",
                    None,
                    Tone::Secondary,
                    !busy,
                    30.,
                ),
                &lib.review,
            )
            .when(!busy, |b| {
                b.on_click(cx.listener(|app, _, w, cx| app.review_draft(w, cx)))
            });
            let (generation_model, _) = self.routed(crate::routing::Role::Generation);
            let fixed = self.role_is_fixed(crate::routing::Role::Generation);
            let unavailable = fixed && generation_model.id.trim().is_empty();
            let generate_label = if lib.job.is_some() {
                "Stop"
            } else if !fixed && generation_model.id.trim().is_empty() {
                "Choose model"
            } else {
                "Generate code"
            };
            let generate = with_focus(
                button(
                    "generate-node",
                    generate_label,
                    Some((
                        if lib.job.is_some() {
                            UiIcon::Stop
                        } else {
                            UiIcon::Sparkles
                        },
                        false,
                    )),
                    if lib.job.is_some() {
                        Tone::Destructive
                    } else {
                        Tone::Secondary
                    },
                    !lib.saving && !unavailable,
                    d::BUTTON_HEIGHT,
                ),
                &self.focus_modal_aux,
            )
            .when(!lib.saving && !unavailable, |b| {
                b.on_click(cx.listener(|app, _, window, cx| app.generate_node(window, cx)))
            });
            let model_name = if unavailable {
                "Unavailable".into()
            } else {
                model_display_label(&generation_model)
            };
            // Account for the panel borders and 20px gutters. Reserve room
            // for the code label, review and generation actions on this row.
            let code_width = max_w.min(px(644.)) - px(42.);
            let model_width = (code_width - px(320.)).clamp(px(84.), px(250.));
            let visible = super::elide_text(
                window,
                cx,
                &model_name,
                model_width - px(if fixed { 22. } else { 48. }),
                px(d::FONT_SECONDARY),
                FontWeight::MEDIUM,
                false,
            );
            let model = if fixed {
                div()
                    .id("node-model")
                    .flex()
                    .items_center()
                    .gap(px(d::SPACE_1_5))
                    .child(icon(UiIcon::Pin, 14., rgb(d::SECONDARY)))
                    .child(hint(visible).min_w_0().flex_shrink().whitespace_nowrap())
                    .tooltip(chrome::hint(format!(
                        "{model_name} · Change in Settings → Model routing"
                    )))
            } else {
                with_focus(
                    button(
                        "node-model",
                        visible,
                        Some((UiIcon::ChevronDown, true)),
                        Tone::Quiet,
                        !busy,
                        30.,
                    )
                    .tooltip(chrome::hint(model_name)),
                    &lib.model,
                )
                .when(!busy, |b| {
                    b.on_click(cx.listener(|app, _, window, cx| app.library_model(window, cx)))
                })
            }
            .min_w_0()
            .flex_shrink()
            .max_w(model_width)
            .overflow_hidden();
            let code = Input::new(&form.fields[4])
                .w(code_width)
                .h(px(145.))
                .px(px(10.))
                .py(px(8.))
                .font_family("monospace")
                .text_size(px(12.5))
                .line_height(px(19.))
                .rounded(px(7.))
                .border_1()
                .border_color(rgb(d::LINE))
                .bg(rgb(d::SUNKEN))
                .disabled(lib.saving);
            let helper = if unavailable {
                "Generation is unavailable. Check Settings → Model routing."
            } else if lib.job.is_some() {
                "Generating a function from the name, description and pins…"
            } else {
                "Generate sends only the name, description and pins to the model. Review suggested Lua and pin changes before using them."
            };
            body = body
                .child(div().flex_none().child(field(0,"Name",35.)))
                .child(div().flex_none().child(field(1,"What should this node do?",77.)))
                .child(div().flex_none().flex().gap(px(14.)).child(field(2,"Inputs",35.)).child(field(3,"Outputs",35.)))
                .child(hint("Use up to six names per side, separated by commas. Leave a side blank for no pins."))
                .child(div().flex_none().flex().gap(px(5.)).items_center().child(caption("LuaJIT")).child(review).child(div().flex_1()).child(model).child(generate))
                .child(div().flex_none().flex().flex_col().w(code_width).child(code))
                .child(hint(helper));
            if form.target.is_none() && !busy {
                let back = with_focus(
                    skin::icon_button("library-back", UiIcon::ArrowLeft, Tone::Quiet, true),
                    &self.focus_modal_cancel,
                )
                .tooltip(chrome::hint("Back to library"))
                .on_click(cx.listener(|app, _, window, cx| {
                    if let Some(Modal::Library(lib)) = app.modal.as_mut() {
                        lib.form = None;
                        lib.scroll = ScrollHandle::new();
                        lib.message = None;
                        app.focus_modal_primary.focus(window);
                        cx.notify();
                    }
                }));
                footer = footer.child(back);
            }
            if form.original.is_some() {
                footer = footer.child(
                    with_focus(
                        button(
                            "library-remove",
                            if form.confirm_delete {
                                "Confirm removal"
                            } else {
                                "Remove"
                            },
                            None,
                            Tone::DangerOutline,
                            !busy,
                            32.,
                        ),
                        &lib.remove,
                    )
                    .when(!busy, |b| {
                        b.on_click(cx.listener(|app, _, w, cx| app.save_template(true, w, cx)))
                    }),
                );
            }
            footer = footer
                .child(div().flex_1())
                .child(
                    with_focus(
                        button(
                            "library-save",
                            if lib.saving {
                                "Saving…"
                            } else if form.original.is_some() {
                                "Save changes"
                            } else {
                                "Save to library"
                            },
                            None,
                            Tone::Secondary,
                            !busy,
                            32.,
                        ),
                        &lib.save,
                    )
                    .when(!busy, |b| {
                        b.on_click(cx.listener(|app, _, w, cx| app.save_template(false, w, cx)))
                    }),
                )
                .child(
                    with_focus(
                        button(
                            "library-place",
                            if form.target.is_some() {
                                "Apply to node"
                            } else {
                                if lib.functions.editing() {
                                    "Add to function"
                                } else {
                                    "Add to canvas"
                                }
                            },
                            None,
                            Tone::Primary,
                            !busy,
                            32.,
                        ),
                        &self.focus_modal_primary,
                    )
                    .when(!busy, |b| {
                        b.on_click(cx.listener(|app, _, w, cx| {
                            let Some(Modal::Library(lib)) = &app.modal else {
                                return;
                            };
                            let Some(form) = &lib.form else {
                                return;
                            };
                            app.place_library_node(form.read(cx), form.target, w, cx);
                        }))
                    }),
                );
        } else if lib.functions.page == Page::Functions {
            title = "Functions";
            height = 454.;
            body = self.function_browser(lib, body, cx);
            footer = footer.child(chrome::modal_note(
                "Add a copy or link a revision. Select a linked card on the canvas to review updates.",
            ));
        } else {
            title = "Node library";
            height = 454.;
            body = body.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(caption("Examples"))
                            .child(hint("Add a workflow or customize a sample node.")),
                    )
                    .child(
                        with_focus(
                            button(
                                "new-template",
                                "New node",
                                Some((UiIcon::Plus, false)),
                                Tone::Secondary,
                                true,
                                33.,
                            ),
                            &self.focus_modal_primary,
                        )
                        .on_click(cx.listener(|app, _, w, cx| app.library_form(None, w, cx))),
                    ),
            );
            for (kits, handles) in Kit::ALL.chunks(2).zip(lib.workflows.chunks(2)) {
                let mut pair = div().flex_none().flex().gap(px(12.));
                for (&kit, focus) in kits.iter().zip(handles) {
                    let (id, title, detail) = kit.label();
                    let card = div()
                        .id(id)
                        .flex_1()
                        .min_w_0()
                        .h(px(66.))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(4.))
                        .px(px(12.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(rgb(if kit == Kit::Learn {
                            d::ACCENT
                        } else {
                            d::LINE
                        }))
                        .bg(rgb(d::SUNKEN))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(d::HOVER)))
                        .tooltip(chrome::hint(if lib.functions.editing() {
                            "Add to function"
                        } else {
                            "Add to canvas"
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(icon(UiIcon::Graph, 16., rgb(d::ACCENT)))
                                .child(caption(title).flex_1().min_w_0().truncate())
                                .child(icon(UiIcon::Plus, 16., rgb(d::ACCENT))),
                        )
                        .child(hint(detail).w_full().truncate());
                    pair = pair.child(with_focus(card, focus).on_click(cx.listener(
                        move |app, _, window, cx| {
                            let result = app
                                .library_editor()
                                .update(cx, |editor, cx| editor.place_starter(kit, window, cx));
                            app.finish_library_placement(result, window, cx);
                        },
                    )));
                }
                body = body.child(pair);
            }
            if lib.loading {
                body = body.child(hint("Loading…"));
            } else {
                for (index, node) in lib.saved.iter().chain(&lib.basics).enumerate() {
                    if index == lib.saved.len() {
                        body = body.child(caption("Basic nodes"));
                    } else if index == 0 {
                        body = body.child(caption("Your nodes"));
                    }
                    let signature = format!(
                        "{}   →   {}",
                        node.blueprint.inputs.join(", "),
                        node.blueprint.outputs.join(", ")
                    );
                    let signature = if node.title == "Clamp value" && node == &example() {
                        format!("Offline example  ·  {signature}")
                    } else {
                        signature
                    };
                    let row = div()
                        .id(("library-item", index))
                        .flex_none()
                        .h(px(60.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgb(d::LINE))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(d::HOVER)))
                        .child(icon(UiIcon::Code, 18., rgb(d::ACCENT)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(caption(node.title.clone()).w_full().truncate())
                                .child(hint(signature).w_full().truncate()),
                        )
                        .child(icon(UiIcon::ChevronRight, 16., rgb(d::TERTIARY)));
                    body = body.child(with_focus(row, &lib.row_focus[index]).on_click(
                        cx.listener(move |app, _, w, cx| app.library_form(Some(index), w, cx)),
                    ));
                }
                if lib.saved.is_empty() {
                    body = body.child(div().flex_none().child(caption("Your nodes")).child(hint(
                        "Choose New node to describe a function or write your own LuaJIT code.",
                    )));
                }
            }
            footer = footer
                .child(hint("Saved nodes are available in every workspace."))
                .child(div().flex_1());
        }
        let frame = modal_frame(644., max_w, max_h)
            .h(px(height).min(max_h))
            .child(if lib.form.is_none() {
                lib.browser_header(close, cx)
            } else {
                modal_header(d::ACCENT, title, None, Some(close), cx)
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .child(Scrollbar::vertical(&lib.scroll)),
            )
            .when_some(lib.message.as_ref(), |frame, msg| {
                frame.child(
                    div()
                        .id("library-error")
                        .flex_none()
                        .max_h(px(68.))
                        .overflow_y_scroll()
                        .bg(rgb(d::DANGER_SOFT))
                        .px(px(18.))
                        .py(px(8.))
                        .text_color(rgb(d::DANGER))
                        .text_size(px(12.))
                        .child(msg.clone()),
                )
            })
            .child(footer);
        chrome::dialog_overlay("library-overlay")
            .child(frame)
            .into_any_element()
    }
}
fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(d::TEXT))
        .child(text.into())
}
fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(rgb(d::SECONDARY))
        .child(text.into())
}
#[cfg(test)]
mod tests {
    use super::{example, example_inputs, names};
    #[test]
    fn example_is_valid_and_its_two_outputs_match_the_pins() {
        let node = example();
        node.check_source().unwrap();
        // Only the hardcoded, trusted example is run by this test.
        let lua = mlua::Lua::new();
        let f: mlua::Function = lua.load(&node.blueprint.code).eval().unwrap();
        let values = example_inputs(&node, None).unwrap();
        let input = lua
            .create_table_from(
                values
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.parse::<i32>().unwrap())),
            )
            .unwrap();
        let result: mlua::Table = f.call(input).unwrap();
        assert_eq!(result.get::<i32>("result").unwrap(), 10);
        assert!(result.get::<bool>("changed").unwrap());
        assert!(example_inputs(&node, Some(uuid::Uuid::new_v4())).is_none());
        let mut other = node;
        other.blueprint.inputs.clear();
        assert!(example_inputs(&other, None).is_none());
    }
    #[test]
    fn blank_pins_mean_no_ports_and_mistakes_are_not_silently_removed() {
        assert!(names("  ").is_empty());
        assert_eq!(names(" a, b, , c"), ["a", "b", "", "c"]);
    }
}

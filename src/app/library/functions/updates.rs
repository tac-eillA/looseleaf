//! Hold the exact graph the user reviewed. Neither opening this view nor a
//! concurrent library save can alter an existing canvas or execute source.
use super::*;
use crate::graph::{FunctionLink, Node};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

pub(super) struct Review {
    before: Graph,
    after: Graph,
    heading: String,
    pages: Vec<String>,
    page: usize,
}

pub(super) fn selected_link(editor: &Editor) -> Option<FunctionLink> {
    editor
        .graph()
        .node(editor.selected_node()?)?
        .links
        .first()
        .copied()
}

fn snapshot(graph: &Graph, node: &Node, text: &mut String) {
    let _ = writeln!(
        text,
        "{} · {} · {}\n{}",
        node.kind.label(),
        node.title,
        node.id,
        node.body
    );
    if let Some(bp) = &node.blueprint {
        let _ = writeln!(
            text,
            "Inputs    {}\nOutputs    {}\n{}",
            bp.inputs.join(", "),
            bp.outputs.join(", "),
            bp.code
        );
    }
    for (pin, value) in &node.input_values {
        let _ = writeln!(text, "Default for {pin} = {value:?}");
    }
    for id in &node.image_ids {
        if let Some(image) = graph.image(*id) {
            let _ = writeln!(
                text,
                "Attachment    {} · {} bytes · {id}",
                image.file_name.as_deref().unwrap_or("Image"),
                image.bytes().len()
            );
        }
    }
    for dep in node.links.iter().skip(1) {
        let _ = writeln!(text, "Dependency    {} · v{}", dep.function, dep.revision);
    }
}

fn changes(before: &Graph, after: &Graph, link: FunctionLink) -> String {
    fn members(graph: &Graph, link: FunctionLink) -> HashMap<NodeId, &Node> {
        graph
            .nodes()
            .iter()
            .filter(|n| n.links.first().is_some_and(|l| l.instance == link.instance))
            .map(|n| (n.id, n))
            .collect()
    }
    let old = members(before, link);
    let new = members(after, link);
    let mut text = String::new();
    for node in before.nodes().iter().filter(|n| old.contains_key(&n.id)) {
        if let Some(next) = new.get(&node.id) {
            let mut a = String::new();
            let mut b = String::new();
            snapshot(before, node, &mut a);
            snapshot(after, next, &mut b);
            if a != b {
                let _ = writeln!(text, "BEFORE\n{a}\nAFTER\n{b}");
            }
        } else {
            text.push_str("REMOVE\n");
            snapshot(before, node, &mut text);
        }
    }
    for node in after
        .nodes()
        .iter()
        .filter(|n| new.contains_key(&n.id) && !old.contains_key(&n.id))
    {
        text.push_str("ADD\n");
        snapshot(after, node, &mut text);
    }
    let wires = |graph: &Graph| {
        graph
            .edges()
            .iter()
            .map(|e| (e.from, e.output.clone(), e.to, e.input.clone()))
            .collect::<HashSet<_>>()
    };
    let a = wires(before);
    let b = wires(after);
    for (label, mut diff) in [
        ("Remove wire", a.difference(&b).collect::<Vec<_>>()),
        ("Add wire", b.difference(&a).collect()),
    ] {
        diff.sort();
        for (from, out, to, input) in diff {
            let _ = writeln!(
                text,
                "{label}    {from}.{} → {to}.{}",
                out.as_deref().unwrap_or("–"),
                input.as_deref().unwrap_or("–")
            );
        }
    }
    if text.is_empty() {
        text.push_str("Only the pinned revision changes. The nodes and connections are unchanged.");
    }
    text
}

impl Review {
    fn new(graph: &Graph, link: FunctionLink, saved: &SavedFunction) -> anyhow::Result<Self> {
        let after =
            graph.updated_instance(link, &saved.graph, saved.info.id, saved.info.revision)?;
        let mut pages = Vec::new();
        let text = changes(graph, &after, link);
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let (page, tail) = rest.split_at(rest.floor_char_boundary(12_000));
            pages.push(page.to_owned());
            rest = tail;
        }
        Ok(Self {
            before: graph.clone(),
            after,
            heading: format!(
                "{}   ·   v{} → v{}",
                saved.name, link.revision, saved.info.revision
            ),
            pages,
            page: 0,
        })
    }
}

impl LooseleafApp {
    pub(super) fn link_controls(
        &self,
        lib: &Library,
        editor: &Editor,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let link = selected_link(editor)?;
        let item = lib
            .functions
            .items
            .iter()
            .find(|f| f.info.id == link.function);
        let newer = item.is_some_and(|f| f.info.revision > link.revision);
        let name = item.map_or("Source unavailable", |f| f.name.as_str());
        let mut row = div()
            .flex_none()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(100.))
                    .child(caption(format!("{name} · v{}", link.revision)).truncate())
                    .child(hint(if newer {
                        "A newer revision is available"
                    } else {
                        "Linked snapshot"
                    })),
            );
        if newer {
            row = row.child(
                with_focus(
                    button(
                        "review-linked",
                        "Review update",
                        None,
                        Tone::Primary,
                        !lib.saving,
                        30.,
                    ),
                    &lib.functions.review_focus,
                )
                .on_click(cx.listener(|app, _, _, cx| app.manage_link(true, cx))),
            );
        }
        Some(
            row.child(
                with_focus(
                    button(
                        "detach-linked",
                        "Detach",
                        None,
                        Tone::Secondary,
                        !lib.saving,
                        30.,
                    ),
                    &lib.functions.detach,
                )
                .tooltip(chrome::hint(
                    "Make this entire linked instance an independent copy",
                ))
                .on_click(cx.listener(|app, _, w, cx| app.detach_link(w, cx))),
            ),
        )
    }

    fn manage_link(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        if lib.saving {
            return;
        }
        lib.message = None;
        lib.scroll = ScrollHandle::new();
        lib.functions.review = None;
        if open {
            let editor = lib
                .functions
                .editor()
                .unwrap_or_else(|| self.editor.clone());
            let editor = editor.read(cx);
            let Some(link) = selected_link(editor) else {
                return;
            };
            let Some(saved) = lib
                .functions
                .items
                .iter()
                .find(|f| f.info.id == link.function)
            else {
                return;
            };
            match Review::new(editor.graph(), link, saved) {
                Ok(review) => lib.functions.review = Some(review),
                Err(e) => lib.message = Some(e.to_string()),
            }
        }
        cx.notify();
    }

    fn detach_link(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        if lib.saving {
            return;
        }
        let editor = lib
            .functions
            .editor()
            .unwrap_or_else(|| self.editor.clone());
        let Some(link) = selected_link(editor.read(cx)) else {
            return;
        };
        let result = editor.update(cx, |editor, cx| {
            let next = editor.graph().detach_function(link.instance)?;
            editor.commit_placement(next, w, cx);
            Ok(())
        });
        self.finish_library_placement(result, w, cx);
    }

    fn apply_link(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        if lib.saving {
            return;
        }
        let Some(review) = lib.functions.review.take() else {
            return;
        };
        let editor = lib
            .functions
            .editor()
            .unwrap_or_else(|| self.editor.clone());
        let result = editor.update(cx, |editor, cx| {
            anyhow::ensure!(
                editor.graph() == &review.before,
                "This graph changed. Review the update again."
            );
            editor.commit_placement(review.after, w, cx);
            Ok(())
        });
        self.finish_library_placement(result, w, cx);
    }

    pub(super) fn review_panel(
        &self,
        lib: &Library,
        body: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let review = lib.functions.review.as_ref().unwrap();
        let mut actions = div()
            .flex_none()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.))
            .child(
                with_focus(
                    button("cancel-link", "Cancel", None, Tone::Secondary, true, 30.),
                    &self.focus_modal_cancel,
                )
                .on_click(cx.listener(|app, _, _, cx| app.manage_link(false, cx))),
            );
        if review.pages.len() > 1 {
            for (label, offset) in [("Previous", -1), ("Next", 1)] {
                let idx = review
                    .page
                    .checked_add_signed(offset)
                    .filter(|p| *p < review.pages.len());
                actions = actions.child(
                    button(label, label, None, Tone::Quiet, idx.is_some(), 30.).when_some(
                        idx,
                        |button, idx| {
                            button.on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(Modal::Library(lib)) = &mut app.modal
                                    && let Some(review) = &mut lib.functions.review
                                {
                                    review.page = idx;
                                    lib.scroll = ScrollHandle::new();
                                    cx.notify();
                                }
                            }))
                        },
                    ),
                );
            }
            actions = actions.child(hint(format!(
                "{} / {}",
                review.page + 1,
                review.pages.len()
            )));
        }
        let apply = with_focus(
            button(
                "apply-link",
                "Apply update",
                None,
                Tone::Primary,
                !lib.saving,
                30.,
            ),
            &self.focus_modal_primary,
        )
        .on_click(cx.listener(|app, _, w, cx| app.apply_link(w, cx)));
        let note = "Review local edits, Lua, pins and wires below. Applying replaces this instance in one undo step. Matching inputs and outside wires stay in place.";
        body.child(actions.child(div().flex_1()).child(apply))
            .child(caption(review.heading.clone()))
            .child(hint(note))
            .child(
                hint(review.pages[review.page].clone())
                    .font_family("monospace")
                    .text_color(rgb(d::TEXT)),
            )
    }
}

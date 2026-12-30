use super::*;
use crate::execution::{self, Outcome};
use std::collections::HashSet;
use std::fmt::Write;

impl Draft {
    pub(super) fn clear_test(&mut self) {
        if let Some(cancel) = self.test.take() {
            cancel.store(true, Ordering::Release);
        }
        self.output = None;
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        self.clear_test();
    }
}

// The interface follows ordinary named pins so users can immediately wire a
// placed group or edit literals without learning a second binding mechanism.
fn interface(graph: &Graph) -> String {
    let mut taken = HashSet::new();
    let mut used = HashSet::new();
    for edge in graph.edges() {
        if let Some(input) = &edge.input {
            taken.insert((edge.to, input));
        }
        if let Some(output) = &edge.output {
            used.insert((edge.from, output));
        }
    }
    let mut lines = String::new();
    for node in graph.nodes() {
        let Some(bp) = &node.blueprint else { continue };
        let inputs = bp
            .inputs
            .iter()
            .filter(|pin| !taken.contains(&(node.id, *pin)))
            .cloned()
            .collect::<Vec<_>>();
        let outputs = bp
            .outputs
            .iter()
            .filter(|pin| !used.contains(&(node.id, *pin)))
            .cloned()
            .collect::<Vec<_>>();
        if inputs.is_empty() && outputs.is_empty() {
            continue;
        }
        let _ = writeln!(
            lines,
            "{}    {} → {}",
            node.title,
            if inputs.is_empty() {
                "–".into()
            } else {
                inputs.join(", ")
            },
            if outputs.is_empty() {
                "–".into()
            } else {
                outputs.join(", ")
            }
        );
    }
    if lines.is_empty() {
        "No free named pins.".into()
    } else {
        lines
    }
}

fn test_results(graph: &Graph, cancel: &AtomicBool) -> anyhow::Result<String> {
    let report = execution::test_offline(graph, cancel)?;
    let mut output = format!(
        "{} of {} executable nodes completed",
        report.completed,
        report.nodes.len()
    );
    for node in graph.nodes() {
        let Some(outcome) = report.nodes.get(&node.id) else {
            continue;
        };
        let value = match outcome {
            Outcome::Done(values) => serde_json::to_string(values)?,
            Outcome::Failed(error) | Outcome::Blocked(error) => error.clone(),
        };
        let _ = write!(
            output,
            "\n{}    {}",
            node.title,
            &value[..value.floor_char_boundary(1024)]
        );
        if value.len() > 1024 {
            output.push('…');
        }
        if output.len() > 16_384 {
            output.push_str("\nMore results omitted.");
            break;
        }
    }
    Ok(output)
}

impl LooseleafApp {
    fn test_draft(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Library(lib)) = &mut self.modal else {
            return;
        };
        let Some(draft) = lib.functions.draft.as_mut() else {
            return;
        };
        if lib.saving {
            return;
        }
        let running = draft.test.is_some();
        draft.clear_test();
        cx.notify();
        if running {
            return;
        }
        let graph = draft.editor.read(cx).graph().clone();
        let cancel = Arc::new(AtomicBool::new(false));
        draft.test = Some(cancel.clone());
        cx.spawn(async move |weak, cx| {
            let token = cancel.clone();
            let result = cx
                .background_spawn(async move { test_results(&graph, &token) })
                .await;
            let _ = weak.update(cx, |app, cx| {
                if let Some(Modal::Library(lib)) = &mut app.modal
                    && let Some(draft) = lib.functions.draft.as_mut()
                    && draft
                        .test
                        .as_ref()
                        .is_some_and(|job| Arc::ptr_eq(job, &cancel))
                {
                    draft.test = None;
                    draft.output = Some(result.unwrap_or_else(|e| format!("Test stopped. {e}")));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn draft_tools(
        &self,
        lib: &Library,
        draft: &Draft,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let state = &lib.functions;
        let editor = draft.editor.read(cx);
        let graph = editor.graph();
        let enabled = !lib.saving;
        let body = div()
            .id("draft-tools")
            .size_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .overflow_y_scroll()
            .track_scroll(&lib.scroll);
        if state.review.is_some() {
            return self.review_panel(lib, body, cx);
        }
        let testable = enabled && graph.nodes().iter().any(|n| n.blueprint.is_some());
        let field = |state: &Entity<InputState>| {
            div().flex_1().min_w_0().child(
                Input::new(state)
                    .w_full()
                    .h(px(32.))
                    .text_size(px(13.))
                    .disabled(!enabled),
            )
        };
        let favorite = with_focus(
            button(
                "toggle-favorite",
                if draft.favorite {
                    "★ Favorite"
                } else {
                    "☆ Favorite"
                },
                None,
                if draft.favorite {
                    Tone::Selected
                } else {
                    Tone::Secondary
                },
                enabled,
                30.,
            ),
            &state.favorite,
        )
        .on_click(cx.listener(|app, _, _, cx| {
            if let Some(Modal::Library(lib)) = &mut app.modal
                && !lib.saving
                && let Some(draft) = &mut lib.functions.draft
            {
                draft.favorite = !draft.favorite;
                cx.notify();
            }
        }));
        let test = with_focus(
            button(
                "test-draft",
                if draft.test.is_some() {
                    "Stop test"
                } else {
                    "Test draft"
                },
                None,
                Tone::Primary,
                testable,
                32.,
            ),
            &state.test,
        )
        .when(testable, |b| {
            b.on_click(cx.listener(|app, _, _, cx| app.test_draft(cx)))
        });
        let help = "Runs the draft locally with its saved inputs. No feed requests or workspace variables.";
        let mut body = body
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(field(&draft.folder))
                    .child(field(&draft.tags))
                    .child(favorite),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(test)
                    .child(div().flex_1().min_w_0().child(hint(help))),
            )
            .when_some(draft.output.as_ref(), |body, output| {
                body.child(
                    hint(output.clone())
                        .font_family("monospace")
                        .text_color(rgb(d::TEXT)),
                )
            })
            .child(caption("Exposed pins   ·   inputs → outputs"))
            .child(hint(interface(graph)))
            .child(caption("Linked dependencies"));
        if let Some(row) = self.link_controls(lib, editor, cx) {
            body = body.child(row);
        }
        let mut seen = HashSet::new();
        for link in graph.nodes().iter().filter_map(|n| n.links.first()) {
            if seen.insert(link.instance) {
                let name = state
                    .items
                    .iter()
                    .find(|f| f.info.id == link.function)
                    .map_or("Source unavailable", |f| f.name.as_str());
                body = body.child(hint(format!("{name}   ·   v{}", link.revision)));
            }
        }
        body = body.child(hint(
            "Link a saved function below. To review an existing link, select one of its cards in the draft first.",
        ));
        let mut count = 0;
        for (i, item) in state.items.iter().enumerate() {
            if !draft.can_link(item) {
                continue;
            }
            count += 1;
            body = body.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(
                        caption(format!("{}   ·   v{}", item.name, item.info.revision)).truncate(),
                    ))
                    .child(
                        with_focus(
                            button(
                                ("nest-fn", i),
                                "Link in draft",
                                None,
                                Tone::Secondary,
                                enabled,
                                30.,
                            ),
                            &state.rows[i][2],
                        )
                        .when(enabled, |b| {
                            b.on_click(
                                cx.listener(move |app, _, w, cx| {
                                    app.place_function(i, true, w, cx)
                                }),
                            )
                        }),
                    ),
            );
        }
        body.when(count == 0, |body| {
            body.child(hint("Save another function to make it available here."))
        })
    }
}

impl Draft {
    pub(super) fn can_link(&self, item: &SavedFunction) -> bool {
        !item.info.id.is_nil()
            && self.original.as_ref().is_none_or(|old| {
                old.info.id != item.info.id
                    && !item
                        .graph
                        .nodes()
                        .iter()
                        .flat_map(|n| &n.links)
                        .any(|l| l.function == old.info.id)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::interface;
    use crate::graph::{Blueprint, Graph, NodeEdit, NodeKind};
    #[test]
    fn interface_tracks_connections_and_free_pins() -> anyhow::Result<()> {
        let mut graph = Graph::new();
        let [a, b] = ["Left", "Right"].map(|name| {
            let id = graph
                .add_node(NodeKind::Function, name, "", 0., 0.)
                .unwrap();
            graph
                .edit_node(
                    id,
                    NodeEdit {
                        blueprint: Some(Some(Blueprint {
                            inputs: vec!["value".into()],
                            outputs: vec!["total".into()],
                            code: "return function(i) return {total = i.value} end".into(),
                        })),
                        ..Default::default()
                    },
                )
                .unwrap();
            id
        });
        graph.connect_ports(a, Some("total".into()), b, Some("value".into()))?;
        assert_eq!(interface(&graph), "Left    value → –\nRight    – → total\n");
        Ok(())
    }
}

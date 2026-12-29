//! Build the entire example on a copy. Placing it never runs a node or fetches a feed.
use super::geometry::{WorldBounds, WorldRect};
use super::*;

/// Give the connected group its own space, including the wires between cards.
/// Prefer the side that keeps the fitted graph most readable. Existing freehand
/// ink contributes to the bounds, just as it does when fitting the camera.
fn group_origin(
    bounds: WorldBounds,
    size: (f32, f32),
    canvas: (f32, f32),
) -> anyhow::Result<(f32, f32)> {
    let (w, h) = size;
    if !bounds.valid {
        return Ok((-w * 0.5, -h * 0.5));
    }
    let gap = 64.;
    let x = (bounds.min_x + bounds.max_x - w) * 0.5;
    let y = (bounds.min_y + bounds.max_y - h) * 0.5;
    let mut best = None;
    for (x, y) in [
        (bounds.max_x + gap, y),
        (x, bounds.max_y + gap),
        (bounds.min_x - w - gap, y),
        (x, bounds.min_y - h - gap),
    ] {
        if clamp_world_pos(x, y) != (x, y) || clamp_world_pos(x + w, y + h) != (x + w, y + h) {
            continue;
        }
        let mut combined = bounds;
        combined.include(&WorldRect { x, y, w, h });
        let zoom = Viewport::fit(&combined, canvas.0, canvas.1).zoom;
        if best.is_none_or(|(previous, _)| zoom > previous) {
            best = Some((zoom, (x, y)));
        }
    }
    best.map(|(_, origin)| origin).ok_or_else(|| {
        anyhow::anyhow!("There’s no room beside this graph. Try the reading plan on a new canvas.")
    })
}

fn daily_reader_graph(existing: &Graph, canvas: (f32, f32)) -> anyhow::Result<Graph> {
    let templates = crate::reading::templates();
    let [news_h, papers_h, plan_h] = templates.each_ref().map(|(node, _)| {
        d::card::FUNCTION_BODY + d::card::pin_rows(&node.blueprint) as f32 * d::card::PIN_ROW
    });
    // Stack the two independent sources and center the plan between them.
    let column = NODE_W + 156.;
    let papers_y = news_h + 48.;
    let sources_h = papers_y + papers_h;
    let height = sources_h.max(plan_h);
    let (x, y) = group_origin(
        model::graph_bounds(existing),
        (column + NODE_W, height),
        canvas,
    )?;
    let source_y = y + (height - sources_h) * 0.5;
    let positions = [
        (x, source_y),
        (x, source_y + papers_y),
        (x + column, y + (height - plan_h) * 0.5),
    ];

    let mut next = existing.clone();
    let mut ids = Vec::with_capacity(3);
    for ((template, inputs), (x, y)) in templates.into_iter().zip(positions) {
        template.check_source()?;
        let id = next.add_node(
            NodeKind::Function,
            template.title,
            template.description,
            x,
            y,
        )?;
        next.edit_node(
            id,
            NodeEdit {
                blueprint: Some(Some(template.blueprint)),
                input_values: Some(inputs),
                ..Default::default()
            },
        )?;
        ids.push(id);
    }
    for (from, pin) in [(ids[0], "news"), (ids[1], "research")] {
        next.connect_ports(from, Some(pin.into()), ids[2], Some(pin.into()))?;
    }
    next.validate()?;
    Ok(next)
}

impl Editor {
    pub(crate) fn place_daily_reader(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let next = daily_reader_graph(&self.graph, self.canvas_size)?;
        self.history.record_with_fit(self.graph.clone(), None, true);
        self.replace_graph(next);
        self.selection = Selection::None;
        self.after_graph_replaced(window, cx);
        self.close_inspector(window, cx);
        self.fit_view(cx);
        window.focus(&self.focus_handle);
        cx.emit(EditorEvent::Changed);
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_ends_stay_on_their_port_rows_at_fractional_zoom() {
        let graph = daily_reader_graph(&Graph::starter(), (1320., 860.)).unwrap();
        for zoom in [0.4, 0.51, 1., 1.56, 1.8] {
            let view = Viewport {
                zoom,
                pan_x: 12.75,
                pan_y: -16.25,
            };
            for node in graph.nodes() {
                let (x, y, w, h) = view.rect_screen(&model::node_rect(node));
                for side in [PortSide::Input, PortSide::Output] {
                    let pins = model::pins(node, side);
                    let expected_x = if side == PortSide::Input { x } else { x + w };
                    for i in 0..pins.map_or(1, <[String]>::len) {
                        let name = model::pin_name(node, side, i);
                        let pos = model::edge_position(node, side, name);
                        assert_eq!(pos, model::pin_position(node, side, i));
                        let (cx, cy) = view.world_to_screen(pos.0, pos.1);
                        let expected_y = if let Some(bp) = &node.blueprint {
                            y + h
                                - (d::card::pin_rows(bp) as f32 - i as f32 - 0.5)
                                    * d::card::PIN_ROW
                                    * zoom
                        } else {
                            y + h * 0.5
                        };
                        assert!((cx - expected_x).abs() < 0.001);
                        assert!((cy - expected_y).abs() < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn reading_plan_places_two_feeds_and_the_time_budget_without_running() {
        let graph = daily_reader_graph(&Graph::new(), (1320., 860.)).unwrap();
        let [news, papers, plan] = graph.nodes() else {
            panic!("expected three nodes")
        };
        assert_eq!(plan.input_values["minutes"], "60");
        assert_eq!(graph.edges().len(), 2);
        for (source, key) in [(news, "news"), (papers, "research")] {
            assert!(graph.edges().iter().any(|e| e.from == source.id
                && e.to == plan.id
                && e.output.as_deref() == Some(key)
                && e.input.as_deref() == Some(key)));
        }
        assert!(model::node_rect(news).bottom() < papers.y);
        assert!(model::node_rect(news).right() < plan.x);
        assert!(news.y < plan.y && plan.y < papers.y);
    }

    #[test]
    fn reading_plan_repeated_insertion_preserves_prior_graph_and_adds_independent_copies() {
        let mut graph = Graph::starter();
        for size in [(1320., 860.), (520., 740.)] {
            let next = daily_reader_graph(&graph, size).unwrap();
            assert_eq!(&next.nodes()[..graph.nodes().len()], graph.nodes());
            assert_eq!(&next.edges()[..graph.edges().len()], graph.edges());
            assert_eq!(next.build_instruction(), graph.build_instruction());
            for new in &next.nodes()[graph.nodes().len()..] {
                let a = model::node_rect(new);
                for old in graph.nodes() {
                    let b = model::node_rect(old);
                    assert!(
                        a.right() < b.x || b.right() < a.x || a.bottom() < b.y || b.bottom() < a.y
                    );
                }
            }
            graph = next;
        }
    }
}

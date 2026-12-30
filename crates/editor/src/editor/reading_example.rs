//! Build the entire example on a copy. Placing it never runs a node or fetches a feed.
use super::geometry::{WorldBounds, WorldRect};
use super::*;
use crate::reading::starter::Kit;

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
        anyhow::anyhow!("There’s no room beside this graph. Try the example on a new canvas.")
    })
}

fn starter_graph(existing: &Graph, canvas: (f32, f32), kit: Kit) -> anyhow::Result<Graph> {
    crate::reading::placement::place(
        existing,
        kit,
        |size| group_origin(model::graph_bounds(existing), size, canvas),
        NODE_W,
        |bp| d::card::FUNCTION_BODY + d::card::pin_rows(bp) as f32 * d::card::PIN_ROW,
    )
}

fn daily_reader_graph(existing: &Graph, canvas: (f32, f32)) -> anyhow::Result<Graph> {
    starter_graph(existing, canvas, Kit::Daily)
}

impl Editor {
    pub fn place_daily_reader(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let next = daily_reader_graph(&self.graph, self.canvas_size)?;
        self.commit_placement(next, window, cx);
        Ok(())
    }
}

impl Editor {
    pub fn place_starter(
        &mut self,
        kit: Kit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let next = starter_graph(&self.graph, self.canvas_size, kit)?;
        self.commit_placement(next, window, cx);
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

#[cfg(test)]
mod starter_tests {
    use super::*;
    #[test]
    fn starters_place_independently_and_leave_no_missing_inputs() {
        let mut graph = Graph::new();
        for (kit, n, w) in [
            (Kit::Learn, 13, 8),
            (Kit::Clean, 3, 2),
            (Kit::Estimate, 3, 2),
            (Kit::Learn, 13, 8),
        ] {
            let next = starter_graph(&graph, (1250., 800.), kit).unwrap();
            assert_eq!(next.nodes().len(), graph.nodes().len() + n);
            assert_eq!(next.edges().len(), graph.edges().len() + w);
            assert_eq!(&next.nodes()[..graph.nodes().len()], graph.nodes());
            assert_eq!(&next.strokes()[..graph.strokes().len()], graph.strokes());
            assert_eq!(
                next.strokes().len() > graph.strokes().len(),
                kit == Kit::Learn
            );
            assert!(!crate::reading::needs_feeds(&next));
            for node in next.nodes() {
                if let Some(bp) = &node.blueprint {
                    for pin in &bp.inputs {
                        let wired = next
                            .edges()
                            .iter()
                            .any(|e| e.to == node.id && e.input.as_ref() == Some(pin));
                        assert_ne!(wired, node.input_values.contains_key(pin));
                    }
                }
                if node.title == "Count words" {
                    assert_eq!(node.input_values["text"].split_whitespace().count(), 450);
                }
            }
            graph = next;
        }
    }
}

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
        anyhow::anyhow!("There’s no room beside this graph. Try the example on a new canvas.")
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

use crate::reading::starter::{self, Kit};

fn starter_graph(existing: &Graph, canvas: (f32, f32), kit: Kit) -> anyhow::Result<Graph> {
    if kit == Kit::Daily {
        return daily_reader_graph(existing, canvas);
    }
    let mut nodes = match kit {
        Kit::Learn => starter::learn(),
        Kit::Clean => starter::clean().to_vec(),
        Kit::Estimate => {
            let mut nodes = starter::estimate().to_vec();
            nodes[2].1.insert("right".into(), "3".into());
            nodes[0].1.insert(
                "text".into(),
                include_str!("reading_sample.txt")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            nodes
        }
        Kit::Daily => unreachable!(),
    };
    let positions: &[(f32, f32)] = if kit == Kit::Learn {
        &[
            (22., 395.),
            (352., 190.),
            (352., 395.),
            (352., 600.),
            (678., 380.),
            (996., 395.),
            (1310., 380.),
        ]
    } else {
        &[(0., 0.), (334., 0.), (668., 0.)]
    };
    let wires: &[(usize, &str, usize, &str)] = match kit {
        Kit::Clean => &[(0, "items", 1, "items"), (1, "unique", 2, "items")],
        Kit::Estimate => &[(0, "count", 1, "words"), (1, "minutes", 2, "left")],
        Kit::Learn => &[
            (0, "collection", 1, "collection"),
            (0, "collection", 2, "collection"),
            (0, "collection", 3, "collection"),
            (1, "items", 4, "a"),
            (2, "items", 4, "b"),
            (3, "items", 4, "c"),
            (4, "items", 5, "items"),
            (5, "sources", 6, "sources"),
        ],
        Kit::Daily => unreachable!(),
    };
    let size = if kit == Kit::Learn {
        (1580., 805.)
    } else {
        (904., 208.)
    };
    let (x, y) = group_origin(model::graph_bounds(existing), size, canvas)?;
    let mut next = existing.clone();
    let mut ids = Vec::new();
    for &(from, _, to, pin) in wires {
        debug_assert!(from < to);
        nodes[to].1.remove(pin);
    }
    for ((template, inputs), &(dx, dy)) in nodes.into_iter().zip(positions) {
        template.check_source()?;
        let id = next.add_node(
            NodeKind::Function,
            template.title,
            template.description,
            x + dx,
            y + dy,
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
    for &(from, out, to, pin) in wires {
        next.connect_ports(ids[from], Some(out.into()), ids[to], Some(pin.into()))?;
    }
    if kit == Kit::Learn {
        for (title, body, dx, dy) in [
            (
                "Start here",
                "Run the sample. For your topic, edit Enter topic and set mode to live.",
                22.,
                30.,
            ),
            (
                "Before I begin",
                "What do I already know? Write one question to guide the search.",
                22.,
                650.,
            ),
            (
                "Things to investigate",
                "Which claims have evidence? Open a source and check the numbers.",
                678.,
                650.,
            ),
            (
                "What I learned",
                "Read the brief. Explain three ideas in your own words.",
                1310.,
                30.,
            ),
            (
                "My next question",
                "What would you explore next? Add a question here.",
                1310.,
                650.,
            ),
            (
                "Sketch your idea",
                "Press B to draw in the space above. E erases ink. V selects notes.",
                996.,
                650.,
            ),
        ] {
            next.add_node(NodeKind::Note, title, body, x + dx, y + dy)?;
        }
        notebook_ink(&mut next, x, y)?;
    }
    next.validate()?;
    Ok(next)
}

// Draw with native strokes so individual marks can be erased and redrawn.
fn notebook_ink(graph: &mut Graph, x: f32, y: f32) -> anyhow::Result<()> {
    use crate::graph::{InkPoint, Stroke};
    let gold = 0xe8a339;
    let blue = 0x369cc5;
    let mut draw = |color, points: &[(f32, f32)]| {
        graph.add_stroke(Stroke {
            color,
            width: 4.,
            points: points
                .windows(2)
                .flat_map(|pair| {
                    let (ax, ay) = pair[0];
                    let (bx, by) = pair[1];
                    let steps = ((bx - ax).hypot(by - ay) / 7.).ceil() as usize;
                    (0..steps).map(move |i| {
                        let t = i as f32 / steps as f32;
                        InkPoint {
                            x: x + ax + (bx - ax) * t,
                            y: y + ay + (by - ay) * t,
                            pressure: 1.,
                        }
                    })
                })
                .chain(points.last().map(|&(dx, dy)| InkPoint {
                    x: x + dx,
                    y: y + dy,
                    pressure: 1.,
                }))
                .collect(),
        })
    };
    // Sun, tilted cell grid, current, house.
    draw(
        gold,
        &[
            (449., 58.),
            (466., 48.),
            (488., 51.),
            (503., 68.),
            (504., 88.),
            (491., 105.),
            (466., 108.),
            (447., 95.),
            (443., 74.),
            (451., 56.),
        ],
    )?;
    for i in 0..8 {
        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        draw(
            gold,
            &[
                (474. + c * 41., 78. + s * 41.),
                (474. + c * 57., 78. + s * 57.),
            ],
        )?;
    }
    draw(
        blue,
        &[
            (635., 112.),
            (666., 44.),
            (778., 41.),
            (752., 110.),
            (634., 113.),
        ],
    )?;
    for offset in [0., 38.] {
        draw(blue, &[(674. + offset, 110.), (702. + offset, 44.)])?;
    }
    draw(blue, &[(651., 78.), (765., 75.)])?;
    draw(
        blue,
        &[(695., 113.), (694., 134.), (669., 135.), (724., 134.)],
    )?;
    draw(
        gold,
        &[
            (953., 25.),
            (905., 85.),
            (936., 81.),
            (917., 134.),
            (967., 65.),
            (937., 69.),
            (953., 25.),
        ],
    )?;
    draw(blue, &[(1090., 77.), (1154., 26.), (1216., 80.)])?;
    draw(
        blue,
        &[(1105., 66.), (1106., 130.), (1200., 128.), (1199., 67.)],
    )?;
    draw(
        blue,
        &[(1142., 129.), (1141., 91.), (1165., 92.), (1166., 129.)],
    )?;
    for a in [551., 800., 987.] {
        draw(gold, &[(a, 80.), (a + 34., 77.), (a + 70., 80.)])?;
        draw(gold, &[(a + 56., 67.), (a + 72., 80.), (a + 55., 91.)])?;
    }
    // Loose ring around the starting card and two marginal arrows.
    draw(
        gold,
        &[
            (66., 380.),
            (167., 373.),
            (253., 382.),
            (275., 424.),
            (272., 543.),
            (244., 588.),
            (81., 592.),
            (14., 575.),
            (4., 482.),
            (12., 406.),
            (43., 382.),
            (91., 375.),
        ],
    )?;
    for a in [140., 1424.] {
        draw(
            blue,
            &[
                (a + 24., 179.),
                (a - 8., 221.),
                (a - 19., 279.),
                (a - 8., 347.),
            ],
        )?;
        draw(blue, &[(a - 27., 329.), (a - 8., 350.), (a + 5., 321.)])?;
    }
    Ok(())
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

//! Layout is computed in world space. All positions go through a single
//! graph edit so a rejected change cannot leave half a selection moved.

use std::collections::{HashMap, HashSet, VecDeque};

use super::geometry::WorldBounds;
use super::model::node_rect;
use crate::graph::{Graph, NodeId};

pub(super) const GRID: f32 = 26.;
const GUIDE_PX: f32 = 5.;
const COLUMN_GAP: f32 = 104.;
const ROW_GAP: f32 = 78.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Arrange {
    Left,
    Right,
    Top,
    Bottom,
    CenterX,
    CenterY,
    DistributeX,
    DistributeY,
    Auto,
}

/// A fully selected frame moves as one rectangle, including while folded.
/// Reserve its expanded footprint so unfolding it cannot cover a neighbour.
/// Partial selections within an open frame can arrange their own contents.
pub(super) fn apply(graph: &mut Graph, ids: &[NodeId], mode: Arrange) -> Result<bool, String> {
    let all = ids.is_empty() && mode == Arrange::Auto;
    let selected: HashSet<_> = ids.iter().copied().collect();
    let mut groups = HashMap::new();
    for frame in graph.frames() {
        if all || frame.nodes.iter().all(|id| selected.contains(id)) {
            for &id in &frame.nodes {
                groups.insert(id, frame.nodes[0]);
            }
        }
    }

    let mut indices = HashMap::new();
    let mut units: Vec<WorldBounds> = Vec::new();
    let mut bounds = WorldBounds::default();
    // Iterate in graph order, independent of click order and hash seeds.
    for node in graph.nodes() {
        if !all && !selected.contains(&node.id) {
            continue;
        }
        let key = groups.get(&node.id).copied().unwrap_or(node.id);
        let i = *indices.entry(key).or_insert_with(|| {
            units.push(WorldBounds::default());
            units.len() - 1
        });
        indices.insert(node.id, i);
        let rect = node_rect(node);
        units[i].include(&rect);
        bounds.include(&rect);
    }
    if units.len() < 2 {
        return Err("Select at least two nodes or frames to arrange.".into());
    }
    let mut targets: Vec<_> = units.iter().map(|b| [b.min_x, b.min_y]).collect();
    match mode {
        Arrange::Auto => auto(graph, &indices, &units, bounds, &mut targets),
        Arrange::DistributeX | Arrange::DistributeY => {
            if units.len() < 3 {
                return Err("Select at least three nodes or frames to distribute.".into());
            }
            distribute(
                &units,
                &mut targets,
                usize::from(mode == Arrange::DistributeY),
            );
        }
        _ => {
            for (unit, target) in units.iter().zip(&mut targets) {
                match mode {
                    Arrange::Left => target[0] = bounds.min_x,
                    Arrange::Right => target[0] = bounds.max_x - unit.width(),
                    Arrange::Top => target[1] = bounds.min_y,
                    Arrange::Bottom => target[1] = bounds.max_y - unit.height(),
                    Arrange::CenterX => {
                        target[0] = bounds.min_x + (bounds.width() - unit.width()) / 2.
                    }
                    Arrange::CenterY => {
                        target[1] = bounds.min_y + (bounds.height() - unit.height()) / 2.
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
    let mut moves = Vec::new();
    for node in graph.nodes() {
        if let Some(&i) = indices.get(&node.id) {
            let x = node.x + (targets[i][0] - units[i].min_x);
            let y = node.y + (targets[i][1] - units[i].min_y);
            if (node.x, node.y) != (x, y) {
                moves.push((node.id, x, y));
            }
        }
    }
    if moves.is_empty() {
        return Ok(false);
    }
    graph.move_nodes(&moves).map_err(|err| err.to_string())?;
    Ok(true)
}

/// Equal *gaps*, not equal centres. Keep the outside positions fixed if
/// there's room, otherwise spread outwards instead of introducing overlap.
fn distribute(units: &[WorldBounds], targets: &mut [[f32; 2]], axis: usize) {
    let size = |i: usize| [units[i].width(), units[i].height()][axis];
    let mut order: Vec<_> = (0..units.len()).collect();
    order.sort_by(|&a, &b| targets[a][axis].total_cmp(&targets[b][axis]));
    let mut pos = targets[order[0]][axis];
    let last = order[order.len() - 1];
    let space = targets[last][axis]
        - pos
        - order[..order.len() - 1]
            .iter()
            .map(|&i| size(i))
            .sum::<f32>();
    let gap = if space < 0. {
        GRID
    } else {
        space / (order.len() - 1) as f32
    };
    for i in order {
        targets[i][axis] = pos;
        pos += size(i) + gap;
    }
}

/// Longest-path layers over the selected subgraph. A valid DAG can acquire
/// a cycle when a frame contains non-adjacent nodes on the same path. In
/// that case seed the next layer from a remaining unit and ignore back edges.
fn auto(
    graph: &Graph,
    indices: &HashMap<NodeId, usize>,
    units: &[WorldBounds],
    bounds: WorldBounds,
    targets: &mut [[f32; 2]],
) {
    let n = units.len();
    let mut successors = vec![Vec::new(); n];
    let mut incoming = vec![0; n];
    for edge in graph.edges() {
        if let (Some(&a), Some(&b)) = (indices.get(&edge.from), indices.get(&edge.to))
            && a != b
        {
            successors[a].push(b);
            incoming[b] += 1;
        }
    }
    let mut queue = VecDeque::new();
    let mut loose = Vec::new();
    let mut depth = vec![0; n];
    let mut columns: Vec<Vec<usize>> = Vec::new();
    let mut visited = vec![false; n];
    for i in 0..n {
        if incoming[i] == 0 {
            if successors[i].is_empty() {
                loose.push(i);
                visited[i] = true;
            } else {
                queue.push_back(i);
            }
        }
    }
    let mut fallback = 0..n;
    while let Some(i) = queue
        .pop_front()
        .or_else(|| fallback.find(|&i| !visited[i]))
    {
        visited[i] = true;
        if depth[i] == columns.len() {
            columns.push(Vec::new());
        }
        columns[depth[i]].push(i);
        for &j in &successors[i] {
            if !visited[j] {
                depth[j] = depth[j].max(depth[i] + 1);
                incoming[j] -= 1;
                if incoming[j] == 0 {
                    queue.push_back(j);
                }
            }
        }
    }

    let mut x = bounds.min_x;
    let mut bottom = bounds.min_y;
    for column in columns {
        let mut width = 0_f32;
        let mut y = bounds.min_y;
        for i in column {
            targets[i] = [x, y];
            width = width.max(units[i].width());
            y += units[i].height() + ROW_GAP;
        }
        x += width + COLUMN_GAP;
        bottom = bottom.max(y);
    }
    // Keep loose notes and disconnected components compact, without
    // stretching the first column of an otherwise short workflow.
    for row in loose.chunks((loose.len() as f32).sqrt().ceil().max(1.) as usize) {
        let mut x = bounds.min_x;
        let mut height = 0_f32;
        for &i in row {
            targets[i] = [x, bottom];
            x += units[i].width() + COLUMN_GAP;
            height = height.max(units[i].height());
        }
        bottom += height + ROW_GAP;
    }
}

/// Return the anchor's new top left and any active guide coordinates.
/// A guide within five screen pixels wins over grid rounding on its axis.
pub(super) fn snap(
    graph: &Graph,
    ids: &[NodeId],
    anchor: NodeId,
    target: (f32, f32),
    zoom: f32,
    grid: bool,
    guides: bool,
) -> ((f32, f32), [Option<f32>; 2]) {
    let mut result = [target.0, target.1];
    let mut lines = [None; 2];
    if grid {
        result = result.map(|v| (v / GRID).round() * GRID);
    }
    if guides && let Some(node) = graph.node(anchor) {
        let mut moving: HashSet<_> = ids.iter().copied().collect();
        moving.insert(anchor);
        let mut bounds = WorldBounds::default();
        for card in graph.nodes() {
            if moving.contains(&card.id) {
                bounds.include(&node_rect(card));
            }
        }
        let left = target.0 + (bounds.min_x - node.x);
        let top = target.1 + (bounds.min_y - node.y);
        let source = [left, top];
        let size = [bounds.width(), bounds.height()];
        let mut best = [GUIDE_PX / zoom; 2];
        // Hidden cards must not attract nearby drags.
        for frame in graph.frames().iter().filter(|f| f.collapsed) {
            moving.extend(frame.nodes.iter().copied());
        }
        for card in graph.nodes() {
            if moving.contains(&card.id) {
                continue;
            }
            let rect = node_rect(card);
            for axis in 0..2 {
                let start = [rect.x, rect.y][axis];
                let length = [rect.w, rect.h][axis];
                for fraction in [0., 0.5, 1.] {
                    let guide = start + length * fraction;
                    let adjustment = guide - (source[axis] + size[axis] * fraction);
                    if adjustment.abs() < best[axis] {
                        best[axis] = adjustment.abs();
                        result[axis] = [target.0, target.1][axis] + adjustment;
                        lines[axis] = Some(guide);
                    }
                }
            }
        }
    }
    ((result[0], result[1]), lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Blueprint, NodeEdit, NodeKind};

    fn add(g: &mut Graph, kind: NodeKind, x: f32, y: f32) -> NodeId {
        g.add_node(kind, "Card", "", x, y).unwrap()
    }

    #[test]
    fn align_respects_mixed_card_sizes_and_leaves_other_cards_alone() {
        let mut g = Graph::new();
        let a = add(&mut g, NodeKind::System, 100., 50.);
        let b = add(&mut g, NodeKind::Note, 400., 500.);
        let spare = add(&mut g, NodeKind::Function, 200., 200.);
        let other = g.node(spare).unwrap().clone();
        for (mode, expected) in [
            (Arrange::Left, [(100., 50.), (100., 500.)]),
            (Arrange::Right, [(400., 50.), (400., 500.)]),
            (Arrange::CenterX, [(250., 50.), (250., 500.)]),
            (Arrange::Top, [(100., 50.), (400., 50.)]),
            (Arrange::Bottom, [(100., 520.), (400., 500.)]),
            (Arrange::CenterY, [(100., 285.), (400., 275.)]),
        ] {
            let mut copy = g.clone();
            assert!(apply(&mut copy, &[b, a], mode).unwrap());
            assert!(!apply(&mut copy, &[a, b], mode).unwrap());
            assert_eq!(
                [a, b].map(|id| {
                    let n = copy.node(id).unwrap();
                    (n.x, n.y)
                }),
                expected
            );
            assert_eq!(copy.node(spare), Some(&other));
        }
    }

    #[test]
    fn distribution_spaces_edges_evenly_and_expands_overlapping_cards() {
        let mut g = Graph::new();
        let a = add(&mut g, NodeKind::System, 0., 0.);
        let b = add(&mut g, NodeKind::Function, 5., 30.);
        let c = add(&mut g, NodeKind::Note, 10., 600.);
        let before = g.clone();
        assert!(apply(&mut g, &[a, b], Arrange::DistributeX).is_err());
        assert_eq!(g, before);
        g.edit_node(
            b,
            NodeEdit {
                blueprint: Some(Some(Blueprint {
                    inputs: vec!["a".into(), "b".into(), "c".into()],
                    outputs: vec![],
                    code: "return {}".into(),
                })),
                ..Default::default()
            },
        )
        .unwrap();
        for mode in [Arrange::DistributeX, Arrange::DistributeY] {
            assert!(apply(&mut g, &[b, c, a], mode).unwrap());
        }
        let [first, mid, last] = [a, b, c].map(|id| node_rect(g.node(id).unwrap()));
        assert_eq!(first.x, 0.);
        assert_eq!(last.y, 600.);
        assert_eq!(mid.x - first.right(), GRID);
        assert_eq!(last.x - mid.right(), GRID);
        assert_eq!(mid.y - first.bottom(), last.y - mid.bottom());
    }

    #[test]
    fn auto_layout_follows_prerequisites_and_packs_disconnected_cards() {
        let mut g = Graph::starter();
        let edges = g.edges().to_vec();
        for _ in 0..18 {
            add(&mut g, NodeKind::Note, 0., 0.);
        }
        assert!(apply(&mut g, &[], Arrange::Auto).unwrap());
        assert!(!apply(&mut g, &[], Arrange::Auto).unwrap());
        assert_eq!(g.edges(), edges);
        for edge in g.edges() {
            assert!(node_rect(g.node(edge.from).unwrap()).right() < g.node(edge.to).unwrap().x);
        }
        for (i, card) in g.nodes().iter().enumerate() {
            let a = node_rect(card);
            for other in &g.nodes()[..i] {
                let b = node_rect(other);
                assert!(a.right() < b.x || b.right() < a.x || a.bottom() < b.y || b.bottom() < a.y);
            }
        }
        g.validate().unwrap();
    }

    #[test]
    fn frames_move_together_even_when_grouping_introduces_a_layout_cycle() {
        let mut g = Graph::starter();
        let ids: Vec<_> = g.nodes().iter().map(|n| n.id).collect();
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        g.group_nodes(&[a, c]).unwrap();
        g.toggle_frame(a).unwrap();
        let loose = g.node(ids[3]).unwrap().clone();
        let offset = |g: &Graph| {
            let (a, c) = (g.node(a).unwrap(), g.node(c).unwrap());
            (c.x - a.x, c.y - a.y)
        };
        let delta = offset(&g);
        for mode in [Arrange::Bottom, Arrange::Auto] {
            assert!(apply(&mut g, &[a, b, c], mode).unwrap());
            assert_eq!(offset(&g), delta);
            assert_eq!(g.node(ids[3]), Some(&loose));
            assert!(g.frames()[0].collapsed);
        }
        assert!(g.node(b).unwrap().x > node_rect(g.node(c).unwrap()).right());
    }

    #[test]
    fn grid_is_optional_and_guides_snap_each_axis_with_a_screen_space_threshold() {
        let mut g = Graph::new();
        let a = add(&mut g, NodeKind::Note, 0., 0.);
        add(&mut g, NodeKind::Note, 100., 500.);
        let target = (103., -41.);
        assert_eq!(
            snap(&g, &[a], a, target, 1., false, false),
            (target, [None; 2])
        );
        assert_eq!(
            snap(&g, &[a], a, target, 1., true, true),
            ((100., -52.), [Some(100.), None])
        );
        assert_eq!(
            snap(&g, &[a], a, target, 1.8, true, true),
            ((104., -52.), [None; 2])
        );
        assert_eq!(
            snap(&g, &[a], a, (240., 508.), 0.5, false, true),
            ((240., 500.), [None, Some(500.)])
        );
    }

    #[test]
    fn guides_ignore_moving_and_hidden_nodes() {
        let mut g = Graph::new();
        let a = add(&mut g, NodeKind::Note, 10., 10.);
        let b = add(&mut g, NodeKind::Note, 100., 100.);
        let c = add(&mut g, NodeKind::Note, 10., 10.);
        let d = add(&mut g, NodeKind::Note, 700., 700.);
        g.group_nodes(&[c, d]).unwrap();
        g.toggle_frame(c).unwrap();
        let target = (11., 11.);
        assert_eq!(
            snap(&g, &[a, b], a, target, 1., false, true),
            (target, [None; 2])
        );
        g.toggle_frame(c).unwrap();
        assert_eq!(
            snap(&g, &[a, b], a, target, 1., false, true),
            ((10., 10.), [Some(10.); 2])
        );
    }
}

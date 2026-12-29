//! Reusable functions are induced subgraphs. Extraction and placement are
//! data-only operations. Both return a checked snapshot without mutating the source.
use super::{
    Frame, Graph, GraphData, MAX_GRAPH_EDGES, MAX_GRAPH_IMAGES, MAX_GRAPH_NODES, NodeId, budget,
};
use crate::design::card::NODE_W;
use anyhow::{Result, ensure};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

mod links;
pub use links::FunctionLink;
pub(super) const MAX_DEPTH: usize = 16;

pub(crate) fn prerequisites(
    end: NodeId,
    incoming: &HashMap<NodeId, Vec<NodeId>>,
) -> HashSet<NodeId> {
    let mut selected = HashSet::from([end]);
    let mut pending = vec![end];
    while let Some(id) = pending.pop() {
        for &from in incoming.get(&id).into_iter().flatten() {
            if selected.insert(from) {
                pending.push(from);
            }
        }
    }
    selected
}

impl Graph {
    /// All ancestors and the endpoint, in stable canvas order.
    pub fn function_dependencies(&self, end: NodeId) -> Result<Vec<NodeId>> {
        self.require_node(end, "save function with node")?;
        let mut incoming: HashMap<_, Vec<_>> = HashMap::new();
        for edge in self.edges() {
            incoming.entry(edge.to).or_default().push(edge.from);
        }
        let keep = prerequisites(end, &incoming);
        Ok(self
            .nodes
            .iter()
            .filter(|n| keep.contains(&n.id))
            .map(|n| n.id)
            .collect())
    }

    pub fn function_fragment(&self, selected: &[NodeId]) -> Result<Graph> {
        ensure!(
            !selected.is_empty(),
            "Select at least one node to save a function."
        );
        self.node_fragment(selected)
    }

    pub(super) fn node_fragment(&self, selected: &[NodeId]) -> Result<Graph> {
        let keep: HashSet<_> = selected.iter().copied().collect();
        let nodes: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| keep.contains(&n.id))
            .cloned()
            .collect();
        ensure!(
            nodes.len() == keep.len(),
            "A selected node no longer exists."
        );
        let images: HashSet<_> = nodes
            .iter()
            .flat_map(|n| n.image_ids.iter().copied())
            .collect();
        let graph = Self::from_data(GraphData {
            version: self.version,
            nodes,
            edges: self
                .edges
                .iter()
                .filter(|e| keep.contains(&e.from) && keep.contains(&e.to))
                .cloned()
                .collect(),
            images: self
                .images
                .iter()
                .filter(|im| images.contains(&im.id))
                .cloned()
                .collect(),
            frames: self
                .frames
                .iter()
                .filter_map(|frame| {
                    let nodes: Vec<_> = frame
                        .nodes
                        .iter()
                        .filter(|id| keep.contains(id))
                        .copied()
                        .collect();
                    (nodes.len() >= 2).then_some(Frame {
                        nodes,
                        collapsed: frame.collapsed,
                    })
                })
                .collect(),
            bookmarks: Vec::new(),
            strokes: Vec::new(),
            build_instruction: None,
        })?;
        graph.validate()?;
        Ok(graph)
    }

    /// Translate the entire group to the right of all cards and ink. Keeping
    /// the original coordinates on a blank canvas also preserves the draft layout.
    fn function_offset(&self, function: &Graph) -> Result<(f64, f64)> {
        let (mut right, mut top) = (f32::NEG_INFINITY, f32::INFINITY);
        for n in self.nodes() {
            right = right.max(n.x + NODE_W);
            top = top.min(n.y);
        }
        for stroke in self.strokes() {
            for p in &stroke.points {
                right = right.max(p.x + stroke.width * 0.5);
                top = top.min(p.y - stroke.width * 0.5);
            }
        }
        if right == f32::NEG_INFINITY {
            return Ok((0., 0.));
        }
        let x = right + 160.;
        ensure!(
            x.is_finite() && x > right && top.is_finite(),
            "There is no room for the function beside the existing canvas content."
        );
        let left = function
            .nodes
            .iter()
            .map(|n| n.x)
            .fold(f32::INFINITY, f32::min);
        let first = function
            .nodes
            .iter()
            .map(|n| n.y)
            .fold(f32::INFINITY, f32::min);
        Ok((
            f64::from(x) - f64::from(left),
            f64::from(top) - f64::from(first),
        ))
    }

    pub fn insert_function(&self, function: &Graph) -> Result<Graph> {
        ensure!(
            !function.nodes.is_empty(),
            "The saved function has no nodes."
        );
        ensure!(
            function.strokes().is_empty() && function.build_instruction().is_none(),
            "A saved function cannot contain canvas ink or a build instruction."
        );
        self.insert_fragment(function, self.function_offset(function)?)
    }

    pub(super) fn insert_fragment(&self, function: &Graph, (dx, dy): (f64, f64)) -> Result<Graph> {
        ensure!(
            self.node_count() + function.node_count() <= MAX_GRAPH_NODES,
            "Adding these nodes would exceed the {MAX_GRAPH_NODES} node limit."
        );
        ensure!(
            self.edge_count() + function.edge_count() <= MAX_GRAPH_EDGES,
            "Adding these nodes would exceed the {MAX_GRAPH_EDGES} wire limit."
        );
        function.validate()?;
        let mut result = self.clone();
        // Saved IDs are local to their graph. Reuse immutable image bytes
        // even when two documents have assigned the same ID to different data.
        let mut image_ids = HashMap::new();
        if !function.images.is_empty() {
            let mut known: HashMap<_, _> =
                self.images.iter().map(|im| (im.bytes(), im.id)).collect();
            for im in function.images() {
                let id = *known.entry(im.bytes()).or_insert_with(|| {
                    let mut copy = im.clone();
                    copy.id = Uuid::new_v4();
                    let id = copy.id;
                    result.images.push(copy);
                    id
                });
                ensure!(
                    result.image_count() <= MAX_GRAPH_IMAGES,
                    "Adding these nodes would exceed the {MAX_GRAPH_IMAGES} image limit."
                );
                image_ids.insert(im.id, id);
            }
        }
        let mut ids = HashMap::new();
        let mut instances = HashMap::new();
        for source in function.nodes() {
            let mut node = source.clone();
            node.id = Uuid::new_v4();
            for link in &mut node.links {
                link.instance = *instances.entry(link.instance).or_insert_with(Uuid::new_v4);
            }
            ids.insert(source.id, node.id);
            node.x = (f64::from(source.x) + dx) as f32;
            node.y = (f64::from(source.y) + dy) as f32;
            ensure!(
                node.x + NODE_W > node.x && node.y.is_finite(),
                "The new nodes are outside the canvas coordinate range."
            );
            let mut attached = HashSet::new();
            node.image_ids.retain_mut(|id| {
                *id = image_ids[id];
                attached.insert(*id)
            });
            result.nodes.push(node);
        }
        for source in function.edges() {
            let mut edge = source.clone();
            edge.id = Uuid::new_v4();
            edge.from = ids[&source.from];
            edge.to = ids[&source.to];
            result.edges.push(edge);
        }
        result
            .frames
            .extend(function.frames.iter().map(|frame| Frame {
                nodes: frame.nodes.iter().map(|id| ids[id]).collect(),
                collapsed: frame.collapsed,
            }));
        result.encoded_len = budget::graph_encoded_len(&result);
        result.validate()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::InkPoint;
    use crate::graph::{Blueprint, NodeEdit, NodeKind, Stroke};
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;
    use std::sync::Arc;

    fn png(red: u8) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        RgbaImage::from_pixel(2, 2, Rgba([red, 0, 0, 255]))
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn ink() -> Stroke {
        Stroke {
            points: vec![InkPoint {
                x: 1640.,
                y: -100.,
                pressure: 1.,
            }],
            width: 16.,
            color: 0x123456,
        }
    }

    fn process() -> Result<(Graph, [NodeId; 5])> {
        let mut g = Graph::new();
        // Deliberately different creation and dependency orders.
        let end = g.add_node(NodeKind::Note, "Review", "Read", 690., 20.)?;
        let a = g.add_node(NodeKind::Function, "A", "Collect", -90., -5.)?;
        let b = g.add_node(NodeKind::Function, "B", "Summarize", 300., 50.)?;
        let guide = g.add_node(NodeKind::System, "Rules", "Ask first", -420., 22.)?;
        let extra = g.add_node(NodeKind::Note, "Later", "Outside", 900., 50.)?;
        for id in [a, b] {
            g.edit_node(
                id,
                NodeEdit {
                    blueprint: Some(Some(Blueprint {
                        inputs: vec!["one".into(), "two".into()],
                        outputs: vec!["left".into(), "right".into()],
                        code: "error('this draft must never run during save or insertion')".into(),
                    })),
                    input_values: Some([("one".into(), "literal 🌿".into())].into()),
                    ..Default::default()
                },
            )?;
        }
        g.connect_ports(a, Some("right".into()), b, Some("two".into()))?;
        g.connect(a, b)?;
        g.connect(b, end)?;
        g.connect(guide, a)?;
        g.connect(guide, end)?;
        g.connect(end, extra)?;
        g.attach_image_bytes(extra, Some("outside.png".into()), &png(1))?;
        g.attach_image_bytes(a, Some("shared.png".into()), &png(2))?;
        g.attach_image_bytes(b, None, &png(2))?;
        g.attach_image_bytes(b, Some("second.png".into()), &png(3))?;
        g.add_stroke(ink())?;
        g.set_build_instruction(Some("Keep local".into()))?;
        Ok((g, [end, a, b, guide, extra]))
    }

    #[test]
    fn exact_fragment_keeps_instance_data_and_only_internal_dependencies() -> Result<()> {
        let (g, [end, a, b, guide, extra]) = process()?;
        assert_eq!(g.function_dependencies(end)?, [end, a, b, guide]);
        assert_eq!(g.function_dependencies(guide)?, [guide]);
        assert_eq!(g.function_dependencies(b)?, [a, b, guide]);
        let fragment = g.function_fragment(&[b, a, a])?;
        assert_eq!(fragment.nodes(), &g.nodes()[1..3]);
        assert_eq!(fragment.edges(), &g.edges()[..2]);
        assert_eq!(fragment.images(), &g.images()[1..]);
        assert_eq!(fragment.node(b).unwrap().input_values["one"], "literal 🌿");
        assert!(fragment.build_instruction().is_none());
        assert!(fragment.strokes().is_empty());
        assert!(fragment.node(extra).is_none());
        assert_eq!(Graph::from_json(&fragment.to_json()?)?, fragment);
        assert!(g.function_fragment(&[]).is_err());
        assert!(g.function_fragment(&[a, Uuid::nil()]).is_err());
        assert!(g.function_dependencies(Uuid::nil()).is_err());
        Ok(())
    }

    #[test]
    fn clipboard_keeps_internal_named_wires_attachments_and_frames_after_deletion() -> Result<()> {
        let (mut source, [_, a, b, ..]) = process()?;
        source.group_nodes(&[b, a])?;
        source.toggle_frame(a)?;
        let clip = source.copy_nodes(&[b, a])?;
        let original = source.clone();
        source.delete_nodes(&[a, b])?;
        assert_eq!(source.image_count(), 1);
        assert_eq!(source.edge_count(), 2);
        assert!(source.frames().is_empty());
        assert_eq!(Graph::from_json(&source.to_json()?)?, source);

        let mut dest = Graph::new();
        let ids = dest.paste_nodes(&clip, 50., -10.)?;
        assert_eq!(ids.len(), 2);
        assert!(!ids.contains(&a) && !ids.contains(&b));
        assert_eq!(dest.frames()[0].nodes, ids);
        assert!(dest.frames()[0].collapsed);
        assert_eq!(dest.node_count(), 2);
        assert_eq!(dest.edge_count(), 2);
        assert_eq!(dest.image_count(), 2);
        assert!(dest.strokes().is_empty() && dest.build_instruction().is_none());
        for (edge, old) in dest.edges().iter().zip(original.edges()) {
            assert_eq!((edge.from, edge.to), (ids[0], ids[1]));
            assert_ne!(edge.id, old.id);
            assert_eq!(edge.output, old.output);
            assert_eq!(edge.input, old.input);
        }
        for (id, old) in ids.iter().zip([a, b]) {
            let new_node = dest.node(*id).unwrap();
            let old_node = original.node(old).unwrap();
            assert_eq!(new_node.x, old_node.x + 50.);
            assert_eq!(new_node.y, old_node.y - 10.);
            assert_eq!(new_node.blueprint, old_node.blueprint);
            assert_eq!(new_node.input_values, old_node.input_values);
            assert_eq!(new_node.image_ids.len(), old_node.image_ids.len());
        }
        let next = dest.paste_nodes(&clip, 100., 200.)?;
        assert_eq!(dest.image_count(), 2);
        assert_eq!(dest.frames()[1].nodes, next);
        dest.delete_nodes(&ids)?;
        assert_eq!(dest.image_count(), 2);
        assert_eq!(dest.frames()[0].nodes, next);
        assert_eq!(Graph::from_json(&dest.to_json()?)?, dest);
        Ok(())
    }

    #[test]
    fn repeated_insertion_is_editable_independent_and_preserves_all_wire_variants() -> Result<()> {
        let (source, [end, ..]) = process()?;
        let function = source.function_fragment(&source.function_dependencies(end)?)?;
        let once = source.insert_function(&function)?;
        let mut twice = once.insert_function(&function)?;
        let start = source.node_count();
        let size = function.node_count();
        assert_eq!(twice.node_count(), start + 2 * size);
        assert_eq!(&twice.nodes()[..start], source.nodes());
        assert_eq!(&twice.edges()[..source.edge_count()], source.edges());
        assert_eq!(twice.images(), source.images());
        assert_eq!(twice.strokes(), source.strokes());
        assert_eq!(twice.build_instruction(), source.build_instruction());
        for copy in 0..2 {
            let first = start + copy * size;
            let group = &twice.nodes()[first..first + size];
            let prior_right = twice.nodes()[..first]
                .iter()
                .map(|n| n.x + NODE_W)
                .fold(1648., f32::max);
            for (node, original) in group.iter().zip(function.nodes()) {
                assert!(node.x > prior_right);
                assert_eq!(node.x - group[0].x, original.x - function.nodes()[0].x);
                assert_eq!(node.y - group[0].y, original.y - function.nodes()[0].y);
                assert_ne!(node.id, original.id);
                assert_eq!(node.kind, original.kind);
                assert_eq!(node.blueprint, original.blueprint);
                assert_eq!(node.input_values, original.input_values);
                assert_eq!(node.image_ids, original.image_ids);
            }
            let offset = source.edge_count() + copy * function.edge_count();
            for (wire, original) in twice.edges()[offset..].iter().zip(function.edges()) {
                assert_ne!(wire.id, original.id);
                assert_eq!(
                    wire.from,
                    group[function.require_node(original.from, "locate")?].id
                );
                assert_eq!(
                    wire.to,
                    group[function.require_node(original.to, "locate")?].id
                );
                assert_eq!(wire.input, original.input);
                assert_eq!(wire.output, original.output);
            }
        }
        let first_copy = twice.nodes()[start + 1].id;
        let second_copy = twice.nodes()[start + size + 1].id;
        twice.edit_node(
            second_copy,
            NodeEdit {
                title: Some("Edited".into()),
                ..Default::default()
            },
        )?;
        twice.detach_image(second_copy, function.images()[0].id)?;
        assert_eq!(twice.node(first_copy).unwrap().title, "A");
        assert_eq!(twice.node(first_copy).unwrap().image_ids.len(), 1);
        assert_eq!(function.nodes()[1].title, "A");
        assert_eq!(twice.encoded_len, serde_json::to_vec(&twice)?.len() + 1);
        assert_eq!(Graph::from_json(&twice.to_json()?)?, twice);
        Ok(())
    }

    #[test]
    fn image_identity_collisions_cannot_replace_an_existing_attachment() -> Result<()> {
        let mut dest = Graph::new();
        let old = dest.add_node(NodeKind::Note, "Keep", "", 0., 0.)?;
        let original = dest.attach_image_bytes(old, None, &png(7))?.image_id;
        let mut f = Graph::new();
        let new = f.add_node(NodeKind::System, "Copy", "", 0., 0.)?;
        let incoming = f
            .attach_image_bytes(new, Some("new.png".into()), &png(9))?
            .image_id;
        let f = Graph::from_json(
            &f.to_json()?
                .replace(&incoming.to_string(), &original.to_string()),
        )?;
        let merged = dest.insert_function(&f)?;
        let imported = merged.nodes()[1].image_ids[0];
        assert_ne!(imported, original);
        assert_eq!(merged.image(original).unwrap().bytes(), png(7));
        let image = merged.image(imported).unwrap();
        assert_eq!(image.file_name.as_deref(), Some("new.png"));
        assert_eq!(image.bytes(), png(9));
        assert!(Arc::ptr_eq(&image.data, &f.images()[0].data));
        assert_eq!(merged.insert_function(&f)?.image_count(), 2);
        Ok(())
    }

    #[test]
    fn inserting_a_group_checks_the_combined_node_limit_before_copying() -> Result<()> {
        let mut canvas = Graph::new();
        for i in 1..MAX_GRAPH_NODES {
            canvas.add_node_with_id(Uuid::from_u128(i as u128), NodeKind::Note, "", "", 0., 0.)?;
        }
        let f = canvas.function_fragment(&[Uuid::from_u128(1), Uuid::from_u128(2)])?;
        let error = canvas.insert_function(&f).unwrap_err();
        assert!(error.to_string().contains("node limit"));
        assert_eq!(canvas.node_count(), MAX_GRAPH_NODES - 1);
        Ok(())
    }

    #[test]
    fn invalid_or_unplaceable_process_leaves_both_inputs_untouched() -> Result<()> {
        let (source, [end, ..]) = process()?;
        let fragment = source.function_fragment(&[end])?;
        let mut dest = Graph::new();
        dest.add_node(NodeKind::Note, "Far", "", 1e30, 0.)?;
        let previous = dest.clone();
        assert!(dest.insert_function(&fragment).is_err());
        assert!(dest.insert_function(&Graph::new()).is_err());
        assert!(dest.insert_function(&source).is_err());
        assert_eq!(dest, previous);
        let inserted = Graph::new().insert_function(&fragment)?;
        assert_eq!(inserted.nodes()[0].x, fragment.nodes()[0].x);
        assert_ne!(inserted.nodes()[0].id, end);
        Ok(())
    }
}

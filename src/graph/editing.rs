//! Canvas-only metadata and atomic selection edits. Frames never alter graph
//! dependencies, and neither frames nor saved views are sent in build briefs.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};

use super::{Edge, Graph, Node, NodeId, budget, de};

/// A node belongs to at most one frame. Geometry follows the member cards.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    #[serde(deserialize_with = "de::deserialize_members")]
    pub nodes: Vec<NodeId>,
    pub collapsed: bool,
}

/// A saved world-space center and zoom, independent of window size.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bookmark {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

pub const MAX_BOOKMARKS: usize = 32;

impl Bookmark {
    fn validate(self) -> Result<()> {
        ensure!(
            self.zoom.is_finite()
                && self.zoom > 0.
                && (self.x * self.zoom).is_finite()
                && (self.y * self.zoom).is_finite(),
            "A bookmark needs a finite canvas position and a positive zoom."
        );
        Ok(())
    }
}

/// Private, validated snapshot. The clipboard survives edits or deletion
/// of the source and does not include ink, bookmarks or build instructions.
#[derive(Debug, Clone)]
pub struct NodeClipboard(Graph);

impl Graph {
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    pub fn bookmarks(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    pub(super) fn validate_editor_state(&self, nodes: &HashMap<NodeId, &Node>) -> Result<()> {
        let mut seen = HashSet::new();
        for frame in &self.frames {
            ensure!(frame.nodes.len() >= 2, "A frame needs at least two nodes.");
            for id in &frame.nodes {
                ensure!(
                    nodes.contains_key(id),
                    "Frame references missing node {id}."
                );
                ensure!(
                    seen.insert(id),
                    "Node {id} occurs more than once in frames."
                );
            }
        }
        ensure!(self.bookmarks.len() <= MAX_BOOKMARKS, "Too many bookmarks.");
        for bookmark in self.bookmarks() {
            bookmark.validate()?;
        }
        Ok(())
    }

    fn selection_ids(&self, ids: &[NodeId]) -> Result<HashSet<NodeId>> {
        ensure!(!ids.is_empty(), "Select at least one node.");
        let ids: HashSet<_> = ids.iter().copied().collect();
        ensure!(
            self.nodes.iter().filter(|n| ids.contains(&n.id)).count() == ids.len(),
            "A selected node no longer exists."
        );
        Ok(ids)
    }

    fn replace_frames(&mut self, next: Vec<Frame>) -> Result<()> {
        self.encoded_len = budget::check_encoded_change(
            self.encoded_len,
            budget::frames_field_len(&self.frames),
            budget::frames_field_len(&next),
            "edit frames",
        )?;
        self.frames = next;
        Ok(())
    }

    /// Removing nodes cannot increase the encoded size. Drop any frame with
    /// fewer than two surviving members, including after single-node removal.
    fn prune_frames(&mut self, keep: impl Fn(NodeId) -> bool) {
        let old = budget::frames_field_len(&self.frames);
        self.frames.retain_mut(|frame| {
            frame.nodes.retain(|id| keep(*id));
            frame.nodes.len() >= 2
        });
        self.encoded_len = budget::remove_encoded_bytes(
            self.encoded_len,
            old - budget::frames_field_len(&self.frames),
        );
    }

    /// Move selected nodes into a new expanded frame in stable canvas order.
    pub fn group_nodes(&mut self, ids: &[NodeId]) -> Result<()> {
        let selected = self.selection_ids(ids)?;
        ensure!(selected.len() >= 2, "Select at least two nodes to group.");
        let mut frames = self.frames.clone();
        frames.retain_mut(|frame| {
            frame.nodes.retain(|id| !selected.contains(id));
            frame.nodes.len() >= 2
        });
        frames.push(Frame {
            nodes: self
                .nodes
                .iter()
                .map(|node| node.id)
                .filter(|id| selected.contains(id))
                .collect(),
            collapsed: false,
        });
        self.replace_frames(frames)
    }

    /// Dissolve each frame touched by the selection.
    pub fn ungroup_nodes(&mut self, ids: &[NodeId]) -> Result<()> {
        let selected = self.selection_ids(ids)?;
        let mut frames = self.frames.clone();
        frames.retain(|frame| !frame.nodes.iter().any(|id| selected.contains(id)));
        ensure!(
            frames.len() < self.frames.len(),
            "Select a grouped node first."
        );
        self.replace_frames(frames)
    }

    pub fn toggle_frame(&mut self, member: NodeId) -> Result<()> {
        let mut frames = self.frames.clone();
        let frame = frames
            .iter_mut()
            .find(|frame| frame.nodes.contains(&member))
            .ok_or_else(|| anyhow!("Select a grouped node first."))?;
        frame.collapsed = !frame.collapsed;
        self.replace_frames(frames)
    }

    pub fn add_bookmark(&mut self, bookmark: Bookmark) -> Result<()> {
        bookmark.validate()?;
        ensure!(
            self.bookmarks.len() < MAX_BOOKMARKS,
            "Remove a bookmark first. This canvas has {MAX_BOOKMARKS} bookmarks."
        );
        let mut next = self.bookmarks.clone();
        next.push(bookmark);
        self.encoded_len = budget::check_encoded_change(
            self.encoded_len,
            budget::bookmarks_field_len(&self.bookmarks),
            budget::bookmarks_field_len(&next),
            "add bookmark",
        )?;
        self.bookmarks = next;
        Ok(())
    }

    pub fn remove_bookmark(&mut self, index: usize) -> Result<()> {
        ensure!(
            index < self.bookmarks.len(),
            "This bookmark no longer exists."
        );
        let old = budget::bookmarks_field_len(&self.bookmarks);
        self.bookmarks.remove(index);
        self.encoded_len = budget::remove_encoded_bytes(
            self.encoded_len,
            old - budget::bookmarks_field_len(&self.bookmarks),
        );
        Ok(())
    }

    /// Apply absolute coordinates in one edit. Validate the final byte count
    /// before writing any positions, without cloning node bodies during drag.
    pub fn move_nodes(&mut self, positions: &[(NodeId, f32, f32)]) -> Result<()> {
        let mut updates = HashMap::with_capacity(positions.len());
        for &(id, x, y) in positions {
            ensure!(
                x.is_finite() && y.is_finite(),
                "Canvas coordinates must be finite."
            );
            ensure!(
                updates.insert(id, (x, y)).is_none(),
                "A node cannot move twice in one edit."
            );
        }
        let mut delta = 0i128;
        let mut moves = Vec::with_capacity(updates.len());
        for (index, node) in self.nodes.iter().enumerate() {
            if let Some(&(x, y)) = updates.get(&node.id) {
                delta += (budget::json_f32_len(x) + budget::json_f32_len(y)) as i128
                    - (budget::json_f32_len(node.x) + budget::json_f32_len(node.y)) as i128;
                moves.push((index, x, y));
            }
        }
        ensure!(
            moves.len() == positions.len(),
            "A selected node no longer exists."
        );
        self.encoded_len = budget::check_encoded_delta(self.encoded_len, delta, "move nodes")?;
        for (index, x, y) in moves {
            self.nodes[index].x = x;
            self.nodes[index].y = y;
        }
        Ok(())
    }

    pub fn copy_nodes(&self, selected: &[NodeId]) -> Result<NodeClipboard> {
        ensure!(!selected.is_empty(), "Select at least one node to copy.");
        self.node_fragment(selected).map(NodeClipboard)
    }

    /// Insert fresh instances and internal wires, returning IDs in canvas order.
    pub fn paste_nodes(
        &mut self,
        clipboard: &NodeClipboard,
        dx: f32,
        dy: f32,
    ) -> Result<Vec<NodeId>> {
        let next = self.insert_fragment(&clipboard.0, (f64::from(dx), f64::from(dy)))?;
        let ids = next.nodes[self.nodes.len()..]
            .iter()
            .map(|node| node.id)
            .collect();
        *self = next;
        Ok(ids)
    }

    /// Remove incident wires, orphaned images and stale frame members in one pass.
    pub fn delete_nodes(&mut self, ids: &[NodeId]) -> Result<()> {
        let selected = self.selection_ids(ids)?;
        self.remove_matching(|id| selected.contains(&id));
        Ok(())
    }

    /// Shared by single-card deletion and bulk edits. Account for only the
    /// removed records so even a large remaining drawing or body is untouched.
    pub(super) fn remove_matching(
        &mut self,
        selected: impl Fn(NodeId) -> bool,
    ) -> (Vec<Node>, Vec<Edge>) {
        let old_nodes = self.nodes.len();
        let old_edges = self.edges.len();
        let removed: Vec<_> = self.nodes.extract_if(.., |n| selected(n.id)).collect();
        if removed.is_empty() {
            return (removed, Vec::new());
        }
        let incident: Vec<_> = self
            .edges
            .extract_if(.., |e| selected(e.from) || selected(e.to))
            .collect();
        let nodes_len = budget::array_removed_elements_delta(
            old_nodes,
            removed.len(),
            removed.iter().map(budget::node_len).sum(),
        );
        let edges_len = budget::array_removed_elements_delta(
            old_edges,
            incident.len(),
            incident.iter().map(budget::edge_len).sum(),
        );
        self.encoded_len = budget::remove_encoded_bytes(self.encoded_len, nodes_len + edges_len);
        self.prune_frames(|id| !selected(id));
        self.remove_unreferenced_images();
        (removed, incident)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{MAX_GRAPH_FILE_BYTES, MAX_GRAPH_NODES};
    use serde_json::json;

    const VIEW: Bookmark = Bookmark {
        x: -243.25,
        y: 289.,
        zoom: 0.75,
    };

    fn check_snapshot(graph: &Graph) -> Result<()> {
        assert_eq!(graph.encoded_len, serde_json::to_vec(graph)?.len() + 1);
        assert_eq!(
            graph.to_json()?.len(),
            graph.encoded_len + budget::pretty_overhead(graph)
        );
        assert_eq!(&Graph::from_json(&graph.to_json()?)?, graph);
        Ok(())
    }

    #[test]
    fn frames_and_views_are_optional_and_keep_the_brief_unchanged() -> Result<()> {
        let mut graph = Graph::starter();
        let legacy = graph.to_json()?;
        assert!(!legacy.contains("\"frames\""));
        assert!(!legacy.contains("\"bookmarks\""));
        let original = Graph::from_json(&legacy)?;
        let ids: Vec<_> = graph.nodes().iter().map(|n| n.id).collect();
        graph.group_nodes(&ids[..3])?;
        graph.toggle_frame(ids[1])?;
        graph.add_bookmark(VIEW)?;
        graph.add_bookmark(Bookmark { zoom: 1.25, ..VIEW })?;
        graph.group_nodes(&ids[2..])?;
        assert_eq!(graph.frames()[0].nodes, ids[..2]);
        assert!(graph.frames()[0].collapsed);
        assert_eq!(graph.frames()[1].nodes, ids[2..]);
        assert_eq!(graph.compile()?, original.compile()?);
        check_snapshot(&graph)?;
        graph.remove_bookmark(1)?;
        assert_eq!(graph.bookmarks(), &[VIEW]);
        graph.remove_bookmark(0)?;
        graph.ungroup_nodes(&[ids[1], ids[2]])?;
        assert_eq!(graph, original);
        assert_eq!(graph.to_json()?, legacy);
        Ok(())
    }

    #[test]
    fn membership_and_byte_counts_survive_single_and_batch_removal() -> Result<()> {
        let mut graph = Graph::starter();
        let ids: Vec<_> = graph.nodes().iter().map(|n| n.id).collect();
        graph.group_nodes(&ids)?;
        graph.toggle_frame(ids[0])?;
        graph.remove_node(ids[0])?;
        assert_eq!(graph.frames()[0].nodes, &ids[1..]);
        check_snapshot(&graph)?;
        graph.delete_nodes(&ids[1..3])?;
        assert!(graph.frames().is_empty());
        assert!(graph.edges().is_empty());
        assert_eq!(graph.node_count(), 1);
        check_snapshot(&graph)
    }

    #[test]
    fn invalid_selection_and_over_budget_edits_leave_the_graph_untouched() -> Result<()> {
        let mut graph = Graph::starter();
        let a = graph.nodes()[0].id;
        let b = graph.nodes()[1].id;
        let absent = NodeId::nil();
        let snapshot = graph.clone();
        assert!(graph.group_nodes(&[a, a]).is_err());
        assert!(graph.group_nodes(&[a, absent]).is_err());
        assert!(graph.delete_nodes(&[a, absent]).is_err());
        assert!(graph.copy_nodes(&[a, absent]).is_err());
        assert!(graph.copy_nodes(&[]).is_err());
        assert!(graph.ungroup_nodes(&[b]).is_err());
        assert!(graph.toggle_frame(b).is_err());
        assert!(graph.move_nodes(&[(a, 1., 2.), (b, f32::NAN, 2.)]).is_err());
        assert!(graph.move_nodes(&[(a, 1., 2.), (absent, 3., 4.)]).is_err());
        assert!(graph.move_nodes(&[(a, 1., 2.), (a, 3., 4.)]).is_err());
        assert!(
            graph
                .add_bookmark(Bookmark {
                    x: f32::INFINITY,
                    ..VIEW
                })
                .is_err()
        );
        assert!(graph.remove_bookmark(0).is_err());
        let clip = graph.copy_nodes(&[a, b])?;
        assert!(graph.paste_nodes(&clip, f32::NAN, 0.).is_err());
        assert_eq!(graph, snapshot);
        graph.move_nodes(&[(b, -2.345, 1e-8), (a, 0., -0.)])?;
        assert_eq!(graph.node(a).unwrap().x, 0.);
        assert_eq!(graph.node(b).unwrap().y, 1e-8);
        check_snapshot(&graph)?;

        // Force just the cached mutation budget to its ceiling.
        graph.encoded_len = MAX_GRAPH_FILE_BYTES;
        let full = graph.clone();
        assert!(graph.group_nodes(&[a, b]).is_err());
        assert!(graph.add_bookmark(VIEW).is_err());
        assert!(graph.move_nodes(&[(a, 1234., 5678.)]).is_err());
        assert_eq!(graph, full);
        Ok(())
    }

    #[test]
    fn reject_invalid_frames_and_bookmarks_on_import() -> Result<()> {
        let graph = Graph::starter();
        let a = graph.nodes()[0].id;
        let b = graph.nodes()[1].id;
        let c = graph.nodes()[2].id;
        for frames in [
            json!([{"nodes": [a], "collapsed": true}]),
            json!([{"nodes": [a, b], "collapsed": false}, {"nodes": [b, c], "collapsed": false}]),
            json!([{"nodes": [a, a], "collapsed": true}]),
            json!([{"nodes": [a, NodeId::nil()], "collapsed": false}]),
            json!([{"nodes": vec![a; MAX_GRAPH_NODES + 1], "collapsed": false}]),
        ] {
            let mut bad = serde_json::to_value(&graph)?;
            bad["frames"] = frames;
            assert!(Graph::from_json(&bad.to_string()).is_err());
        }
        let mut bad = serde_json::to_value(&graph)?;
        bad["bookmarks"] = json!([{"x": 1, "y": 2, "zoom": 0}]);
        assert!(Graph::from_json(&bad.to_string()).is_err());
        bad["bookmarks"] = json!(vec![VIEW; MAX_BOOKMARKS + 1]);
        assert!(Graph::from_json(&bad.to_string()).is_err());
        Ok(())
    }
}

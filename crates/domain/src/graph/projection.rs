//! Borrowed views of a document. Neither is a persistence or authorization key.
use super::*;

/// Every variant changes the persisted document. Unknown and mixed edits
/// must invalidate the brief, even if they also rearrange the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphChange {
    Layout,
    Inputs,
}

/// Inputs to Graph::compile on a validated graph. Keep creation and wire
/// order, image references *and* stored payloads. Also retain literals and
/// links conservatively, even though the brief omits runtime values.
#[derive(Clone, Copy, Debug)]
pub struct BriefInputs<'a>(&'a Graph);

impl Graph {
    pub fn brief_inputs(&self) -> BriefInputs<'_> {
        BriefInputs(self)
    }

    /// Card placement for visual consumers, independent of dependency order.
    pub fn card_positions(&self) -> impl Iterator<Item = (NodeKind, f32, f32)> + '_ {
        self.nodes.iter().map(|node| (node.kind, node.x, node.y))
    }

    /// Fast path for a known position-only edit during a drag. With ink the
    /// brief maps every card center into sketch pixels.
    pub fn position_change(&self) -> GraphChange {
        if self.strokes.is_empty() {
            GraphChange::Layout
        } else {
            GraphChange::Inputs
        }
    }

    /// History and batch commands can combine several kinds of mutation.
    pub fn change_from(&self, before: &Self) -> GraphChange {
        if self.brief_inputs() == before.brief_inputs() {
            GraphChange::Layout
        } else {
            GraphChange::Inputs
        }
    }
}

impl PartialEq for BriefInputs<'_> {
    fn eq(&self, other: &Self) -> bool {
        // Exhaustive patterns force new fields to be classified here.
        let Graph {
            version,
            build_instruction,
            nodes,
            edges,
            images,
            strokes,
            frames: _,
            bookmarks: _,
            encoded_len: _,
        } = self.0;
        let rhs = other.0;
        version == &rhs.version
            && build_instruction == &rhs.build_instruction
            && edges == &rhs.edges
            && images == &rhs.images
            // Ink is copy-on-write. An independently loaded drawing is a
            // conservative miss, even when its samples compare numerically equal.
            && (Arc::ptr_eq(strokes, &rhs.strokes) || (strokes.is_empty() && rhs.strokes.is_empty()))
            && nodes.len() == rhs.nodes.len()
            && nodes.iter().zip(&rhs.nodes).all(|(a, b)| same_node_inputs(a, b, !strokes.is_empty()))
    }
}

fn same_node_inputs(node: &Node, other: &Node, has_ink: bool) -> bool {
    let Node {
        id,
        kind,
        title,
        body,
        x,
        y,
        image_ids,
        blueprint,
        input_values,
        links,
    } = node;
    id == &other.id
        && kind == &other.kind
        && title == &other.title
        && body == &other.body
        && image_ids == &other.image_ids
        && blueprint == &other.blueprint
        && input_values == &other.input_values
        && links == &other.links
        // Markdown distinguishes -0.00 from 0.00.
        && (!has_ink || (x.to_bits() == other.x.to_bits() && y.to_bits() == other.y.to_bits()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_creation_order_and_mixed_history_are_brief_inputs() -> Result<()> {
        let mut graph = Graph::new();
        let a = graph.add_node(NodeKind::Function, "A", "first", 1., 0.)?;
        let b = graph.add_node(NodeKind::Function, "B", "second", 2., 0.)?;
        let mut json = serde_json::to_value(&graph)?;
        json["nodes"].as_array_mut().unwrap().reverse();
        let imported = Graph::from_json(&json.to_string())?;
        assert_eq!(imported.change_from(&graph), GraphChange::Inputs);
        assert_eq!(graph.compile()?.node_order, [a, b]);
        assert_eq!(imported.compile()?.node_order, [b, a]);

        let before = graph.clone();
        graph.edit_node(
            a,
            NodeEdit {
                x: Some(99.),
                body: Some("revised".into()),
                ..Default::default()
            },
        )?;
        assert_eq!(graph.change_from(&before), GraphChange::Inputs);
        assert_eq!(before.change_from(&graph), GraphChange::Inputs);
        assert_ne!(graph.compile()?, before.compile()?);
        Ok(())
    }
}

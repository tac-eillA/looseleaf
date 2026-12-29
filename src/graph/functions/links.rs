//! Links refer to complete, pinned snapshots. All evaluation uses the graph on
//! the canvas. Looking up a library entry is only needed for a reviewed update.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FunctionLink {
    pub function: Uuid,
    pub revision: u32,
    pub instance: Uuid,
    pub source: NodeId,
}

impl Graph {
    pub(in crate::graph) fn validate_links(&self) -> Result<()> {
        let mut instances = HashMap::new();
        let mut members = HashSet::new();
        for node in &self.nodes {
            ensure!(
                node.links.len() <= MAX_DEPTH,
                "Functions can nest up to {MAX_DEPTH} levels."
            );
            let mut parent = None;
            for (depth, link) in node.links.iter().enumerate() {
                ensure!(
                    !link.function.is_nil()
                        && !link.instance.is_nil()
                        && !link.source.is_nil()
                        && link.revision > 0,
                    "Invalid function identity or revision."
                );
                ensure!(
                    !node.links[..depth]
                        .iter()
                        .any(|l| l.function == link.function),
                    "A linked function cannot include itself."
                );
                let signature = (parent, link.function, link.revision);
                ensure!(
                    instances
                        .insert(link.instance, signature)
                        .is_none_or(|old| old == signature)
                        && members.insert((link.instance, link.source)),
                    "Inconsistent or duplicate members in a linked function."
                );
                parent = Some(link.instance);
            }
        }
        Ok(())
    }

    fn finish_links(mut self) -> Result<Graph> {
        self.encoded_len = budget::graph_encoded_len(&self);
        self.validate()?;
        Ok(self)
    }

    /// Freeze every dependency as editable nodes, including nested children.
    pub fn independent_copy(&self) -> Graph {
        let mut copy = self.clone();
        for node in &mut copy.nodes {
            node.links.clear();
        }
        copy.encoded_len = budget::graph_encoded_len(&copy);
        copy
    }

    pub fn detach_function(&self, instance: Uuid) -> Result<Graph> {
        let mut copy = self.clone();
        let mut found = false;
        for node in &mut copy.nodes {
            if node.links.first().is_some_and(|l| l.instance == instance) {
                node.links.clear();
                found = true;
            }
        }
        ensure!(found, "Select a linked instance first.");
        copy.finish_links()
    }

    pub fn insert_linked(&self, function: &Graph, id: Uuid, revision: u32) -> Result<Graph> {
        let mut result = self.insert_function(function)?;
        let instance = Uuid::new_v4();
        for (node, source) in result.nodes[self.node_count()..]
            .iter_mut()
            .zip(&function.nodes)
        {
            node.links.insert(
                0,
                FunctionLink {
                    function: id,
                    revision,
                    instance,
                    source: source.id,
                },
            );
        }
        result.finish_links()
    }

    /// Construct a candidate off-canvas. Preserve matching IDs, positions and
    /// instance inputs. Retain every external edge verbatim. Validation rejects
    /// a removed wired pin/node or a new edge that competes for an input.
    pub fn updated_instance(
        &self,
        current: FunctionLink,
        function: &Graph,
        id: Uuid,
        revision: u32,
    ) -> Result<Graph> {
        ensure!(
            id == current.function && revision > current.revision,
            "Select a newer revision of this function."
        );
        let mut originals = HashMap::new();
        let mut members = HashSet::new();
        for node in &self.nodes {
            if let Some(link) = node.links.first()
                && link.instance == current.instance
            {
                ensure!(
                    link.function == id && link.revision == current.revision,
                    "The linked instance has changed."
                );
                originals.insert(link.source, node);
                members.insert(node.id);
            }
        }
        ensure!(
            originals.contains_key(&current.source),
            "Select a linked instance first."
        );
        let (dx, dy) = function
            .nodes
            .iter()
            .find_map(|source| {
                let old = originals.get(&source.id)?;
                Some((
                    f64::from(old.x) - f64::from(source.x),
                    f64::from(old.y) - f64::from(source.y),
                ))
            })
            .unwrap_or_else(|| {
                let old = originals[&current.source];
                let first = function.nodes.first();
                (
                    f64::from(old.x) - first.map_or(0., |n| f64::from(n.x)),
                    f64::from(old.y) - first.map_or(0., |n| f64::from(n.y)),
                )
            });
        ensure!(
            !function.nodes.is_empty()
                && function.strokes().is_empty()
                && function.build_instruction().is_none(),
            "Invalid replacement function."
        );
        let mut base = self.clone();
        let (_, incident) = base.remove_matching(|id| members.contains(&id));
        let mut result = base.insert_fragment(function, (dx, dy))?;
        let mut remap = HashMap::new();
        let mut retained = HashSet::new();
        for (node, source) in result.nodes[base.node_count()..]
            .iter_mut()
            .zip(&function.nodes)
        {
            if let Some(old) = originals.get(&source.id) {
                remap.insert(node.id, old.id);
                retained.insert(old.id);
                node.id = old.id;
                node.x = old.x;
                node.y = old.y;
                if let (Some(before), Some(after)) = (&old.blueprint, &node.blueprint) {
                    for name in after
                        .inputs
                        .iter()
                        .filter(|name| before.inputs.contains(name))
                    {
                        if let Some(value) = old.input_values.get(name) {
                            node.input_values.insert(name.clone(), value.clone());
                        } else {
                            node.input_values.remove(name);
                        }
                    }
                }
            }
            node.links.insert(
                0,
                FunctionLink {
                    function: id,
                    revision,
                    instance: current.instance,
                    source: source.id,
                },
            );
        }
        let mapped = |id| remap.get(&id).copied().unwrap_or(id);
        for edge in &mut result.edges[base.edge_count()..] {
            edge.from = mapped(edge.from);
            edge.to = mapped(edge.to);
        }
        result.edges.extend(
            incident
                .into_iter()
                .filter(|e| !members.contains(&e.from) || !members.contains(&e.to)),
        );
        // Canvas frames are user-owned. Keep surviving members and only import
        // new groups that would not pull anyone out of an existing frame.
        let incoming = result.frames.split_off(base.frames.len());
        result.frames.clone_from(&self.frames);
        let mut grouped = HashSet::new();
        result.frames.retain_mut(|frame| {
            frame
                .nodes
                .retain(|id| !members.contains(id) || retained.contains(id));
            if frame.nodes.len() < 2 {
                return false;
            }
            grouped.extend(frame.nodes.iter().copied());
            true
        });
        for mut frame in incoming {
            frame.nodes.iter_mut().for_each(|id| *id = mapped(*id));
            if frame.nodes.iter().all(|id| !grouped.contains(id)) {
                result.frames.push(frame);
            }
        }
        result.finish_links().map_err(|e| {
            anyhow::anyhow!("Update blocked. Check external wires and the new interface. {e}")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Blueprint, NodeEdit, NodeKind};

    fn add(g: &mut Graph, name: &str) -> Result<NodeId> {
        let id = g.add_node(NodeKind::Function, name, "", 2., 3.)?;
        g.edit_node(
            id,
            NodeEdit {
                blueprint: Some(Some(Blueprint {
                    inputs: vec!["a".into()],
                    outputs: vec!["b".into()],
                    code: "return function(i) return {b=i.a} end".into(),
                })),
                input_values: Some([("a".into(), "5".into())].into()),
                ..Default::default()
            },
        )?;
        Ok(id)
    }

    #[test]
    fn updates_preserve_identity_overrides_external_wiring_and_undo_snapshot() -> Result<()> {
        let mut f = Graph::new();
        let source = add(&mut f, "Source")?;
        let mut canvas = Graph::new();
        let external = add(&mut canvas, "External")?;
        let function = Uuid::new_v4();
        let mut canvas = canvas
            .insert_linked(&f, function, 1)?
            .insert_linked(&f, function, 1)?;
        let member = canvas.nodes()[1].id;
        let other = canvas.nodes()[2].clone();
        canvas.move_nodes(&[(member, 120., 130.)])?;
        canvas.group_nodes(&[member, external])?;
        canvas.edit_node(
            member,
            NodeEdit {
                input_values: Some([("a".into(), "42".into())].into()),
                ..Default::default()
            },
        )?;
        canvas.connect_ports(member, Some("b".into()), external, Some("a".into()))?;
        let link = canvas.node(member).unwrap().links[0];
        let old = canvas.clone();
        f.edit_node(
            source,
            NodeEdit {
                title: Some("Revised".into()),
                ..Default::default()
            },
        )?;
        let new = add(&mut f, "Next")?;
        f.connect_ports(source, Some("b".into()), new, Some("a".into()))?;
        let updated = canvas.updated_instance(link, &f, function, 2)?;
        assert_eq!(canvas, old);
        let n = updated.node(member).unwrap();
        assert_eq!((n.x, n.y), (120., 130.));
        assert_eq!(n.title, "Revised");
        assert_eq!(n.input_values["a"], "42");
        assert_eq!(n.links[0].revision, 2);
        assert_eq!(updated.node(other.id), Some(&other));
        assert!(updated.edges().contains(&old.edges()[0]));
        assert_eq!(updated.frames(), old.frames());
        assert_eq!(updated.edge_count(), 2);
        assert_eq!(updated.encoded_len, serde_json::to_vec(&updated)?.len() + 1);
        assert_eq!(
            updated.encoded_len + budget::pretty_overhead(&updated),
            serde_json::to_vec_pretty(&updated)?.len() + 1
        );
        assert_eq!(Graph::from_json(&updated.to_json()?)?, updated);
        assert!(updated.updated_instance(link, &f, function, 3).is_err());
        f.delete_nodes(&[source])?;
        assert!(canvas.updated_instance(link, &f, function, 3).is_err());
        assert_eq!(canvas, old);
        Ok(())
    }

    #[test]
    fn nested_snapshots_are_bounded_acyclic_and_independent_on_paste() -> Result<()> {
        let mut f = Graph::new();
        add(&mut f, "Inner")?;
        let child = Uuid::new_v4();
        let parent = Uuid::new_v4();
        let draft = Graph::new().insert_linked(&f, child, 2)?;
        let mut canvas = Graph::new().insert_linked(&draft, parent, 5)?;
        assert!(Graph::new().insert_linked(&canvas, child, 3).is_err());
        let node = canvas.nodes()[0].clone();
        assert_eq!(node.links.len(), 2);
        let clip = canvas.copy_nodes(&[node.id])?;
        let pasted = canvas.paste_nodes(&clip, 10., 5.)?[0];
        let copy = canvas.node(pasted).unwrap();
        for (a, b) in node.links.iter().zip(&copy.links) {
            assert_ne!(a.instance, b.instance);
            assert_eq!(a.source, b.source);
        }
        assert!(
            canvas
                .independent_copy()
                .nodes()
                .iter()
                .all(|n| n.links.is_empty())
        );
        let detached = canvas.detach_function(node.links[0].instance)?;
        assert_eq!(detached.node(pasted), Some(copy));
        assert!(detached.node(node.id).unwrap().links.is_empty());
        let mut json = serde_json::to_value(&canvas)?;
        json["nodes"][0]["links"][0]["revision"] = 0.into();
        assert!(Graph::from_json(&json.to_string()).is_err());
        for _ in 2..MAX_DEPTH {
            canvas = Graph::new().insert_linked(&canvas, Uuid::new_v4(), 1)?;
        }
        assert!(
            Graph::new()
                .insert_linked(&canvas, Uuid::new_v4(), 1)
                .is_err()
        );
        Ok(())
    }
}

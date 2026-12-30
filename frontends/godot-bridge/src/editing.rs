//! The clipboard belongs to the editor session, outside document history.
//! Never publish embedded images or executable node bodies to the OS.
use anyhow::{Context, Result};
use looseleaf_domain::graph::{Graph, NodeClipboard, NodeId};

const STEP: f32 = 36.;

#[derive(Default)]
pub(super) struct Clipboard {
    fragment: Option<NodeClipboard>,
    offset: f32,
}

impl Clipboard {
    pub(super) fn copy(&mut self, graph: &Graph, ids: &[NodeId]) -> Result<()> {
        self.fragment = Some(graph.copy_nodes(ids)?);
        self.offset = STEP;
        Ok(())
    }

    pub(super) fn paste(&mut self, graph: &mut Graph) -> Result<()> {
        let clip = self
            .fragment
            .as_ref()
            .context("Copy nodes in Looseleaf first.")?;
        graph.paste_nodes(clip, self.offset, self.offset)?;
        self.offset += STEP;
        Ok(())
    }
}

pub(super) fn duplicate(graph: &mut Graph, ids: &[NodeId]) -> Result<()> {
    let clip = graph.copy_nodes(ids)?;
    graph.paste_nodes(&clip, STEP, STEP)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    #[test]
    fn connected_selection_and_private_clipboard_survive_history() -> Result<()> {
        let mut s = Session::default();
        s.command(r#"{"op":"demo"}"#)?;
        let ids: Vec<_> = s.graph.nodes()[..2].iter().map(|n| n.id).collect();
        s.command(&json!({"op":"group","ids":ids}).to_string())?;
        s.command(&json!({"op":"toggle_frame","id":ids[0]}).to_string())?;
        let original = s.graph.clone();
        s.command(&json!({"op":"duplicate_selection","ids":ids}).to_string())?;
        assert_eq!(s.graph.edges().len(), 5);
        assert_eq!(s.graph.nodes().len(), 6);
        s.command(r#"{"op":"undo"}"#)?;
        s.command(&json!({"op":"copy","ids":ids}).to_string())?;
        assert_eq!(s.graph, original);
        s.command(r#"{"op":"redo"}"#)?;
        s.command(r#"{"op":"undo"}"#)?;
        s.command(&json!({"op":"delete_selection","ids":ids}).to_string())?;
        assert!(s.graph.frames().is_empty());
        s.command(r#"{"op":"undo"}"#)?;
        assert_eq!(s.graph, original);
        s.command(&json!({"op":"ungroup","ids":ids}).to_string())?;
        assert!(s.graph.frames().is_empty());
        s.command(r#"{"op":"new"}"#)?;
        s.command(r#"{"op":"paste"}"#)?;
        s.command(r#"{"op":"paste"}"#)?;
        assert_eq!(s.graph.nodes().len(), 4);
        assert_eq!(s.graph.edges().len(), 2);
        assert_eq!(s.graph.nodes()[2].x, 72.);
        assert_ne!(s.graph.nodes()[0].id, ids[0]);
        s.command(r#"{"op":"undo"}"#)?;
        assert_eq!(s.graph.nodes().len(), 2);
        Ok(())
    }

    #[test]
    fn batch_move_is_one_transaction() -> Result<()> {
        let mut s = Session::default();
        s.command(r#"{"op":"demo"}"#)?;
        let before = s.graph.clone();
        let a = before.nodes()[0].id;
        let b = before.nodes()[1].id;
        let request =
            |id| json!({"op":"move_selection","positions":[[a,1,2],[id,3,4]]}).to_string();
        assert!(s.command(&request(a)).is_err());
        assert_eq!(s.graph, before);
        s.command(&request(b))?;
        assert_eq!(s.graph.nodes()[1].y, 4.);
        s.command(r#"{"op":"undo"}"#)?;
        assert_eq!(s.graph, before);
        assert!(s.undo.is_empty());
        Ok(())
    }
}

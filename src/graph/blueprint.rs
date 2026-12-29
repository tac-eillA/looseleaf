//! Named data ports and reviewable LuaJIT source for reusable Function nodes.
//! This is portable graph data. Opening or compiling a graph never runs code.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use std::fmt;

use super::{NodeKind, de};

/// An independent copy of a node definition. The node's title and body hold
/// its name and plain-English description.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    #[serde(deserialize_with = "de::deserialize_pins")]
    pub inputs: Vec<String>,
    #[serde(deserialize_with = "de::deserialize_pins")]
    pub outputs: Vec<String>,
    #[serde(deserialize_with = "de::deserialize_code")]
    pub code: String,
}

impl Blueprint {
    pub const MAX_PINS: usize = 6;
    pub const MAX_PIN_LEN: usize = 24;
    pub const MAX_CODE_BYTES: usize = 64 * 1024;

    /// Check just the interface, e.g. before requesting code generation.
    pub fn validate_ports(&self) -> Result<()> {
        for (side, names) in [("input", &self.inputs), ("output", &self.outputs)] {
            if names.len() > Self::MAX_PINS {
                bail!("Use at most {} {side}s per node.", Self::MAX_PINS);
            }
            for (index, name) in names.iter().enumerate() {
                if name.is_empty()
                    || name.len() > Self::MAX_PIN_LEN
                    || name.starts_with(|c: char| c.is_ascii_digit())
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    bail!(
                        "Invalid {side} name at position {}. Use up to {} letters (A–Z, a–z), digits and underscores, starting with a letter or underscore.",
                        index + 1,
                        Self::MAX_PIN_LEN
                    );
                }
                if names[..index].contains(name) {
                    bail!("Duplicate {side} “{name}”. Give each {side} a distinct name.");
                }
            }
        }
        Ok(())
    }

    /// Validate the stored definition, without executing or interpreting it.
    pub fn validate(&self) -> Result<()> {
        self.validate_ports()?;
        if self.code.len() > Self::MAX_CODE_BYTES {
            bail!("LuaJIT source exceeds 64 KiB. Shorten the function.");
        }
        if self.code.trim().is_empty() || self.code.contains('\0') {
            bail!("Provide non-empty LuaJIT source without NUL characters.");
        }
        Ok(())
    }

    pub(super) fn check_kind(&self, kind: NodeKind) -> Result<()> {
        if kind != NodeKind::Function {
            bail!(
                "Custom nodes must be Functions. Remove the custom definition before changing kind."
            );
        }
        self.validate()
    }

    pub(crate) fn write_brief(&self, writer: &mut impl fmt::Write) -> fmt::Result {
        writer.write_str("\n**LuaJIT function** — accepts an input table and returns a table keyed by output name.\n")?;
        for (label, names) in [("Inputs", &self.inputs), ("Outputs", &self.outputs)] {
            write!(writer, "- {label}: ")?;
            if names.is_empty() {
                writer.write_str("none")?;
            }
            for (index, name) in names.iter().enumerate() {
                if index > 0 {
                    writer.write_str(", ")?;
                }
                write!(writer, "`{name}`")?;
            }
            writer.write_str("\n")?;
        }
        // An indented block keeps even embedded Markdown fences inside the source.
        writer.write_str("\n")?;
        for line in self.code.lines() {
            writer.write_str("    ")?;
            writer.write_str(line)?;
            writer.write_str("\n")?;
        }
        Ok(())
    }
}

/// Ordinary nodes use an unnamed port. A custom side with an empty list
/// cannot be connected, including through the legacy default-port API.
pub(super) fn check_port(ports: Option<&[String]>, pin: Option<&str>, side: &str) -> Result<()> {
    match (ports, pin) {
        (None, None) => Ok(()),
        (Some(names), Some(name)) if names.iter().any(|n| n == name) => Ok(()),
        (Some(_), None) => bail!("Choose a named {side} on this custom node."),
        (_, Some(_)) => bail!(
            "The connected {side} is missing. Check the {side} name or disconnect the wire first."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Graph, NodeEdit, NodeId, budget};

    fn definition() -> Blueprint {
        Blueprint {
            inputs: vec!["a".into(), "b".into()],
            outputs: vec!["sum".into(), "diff".into()],
            code: "return function(input)\n  return {sum = input.a + input.b, diff = input.a - input.b}\nend".into(),
        }
    }

    fn add(graph: &mut Graph, name: &str) -> NodeId {
        let id = graph
            .add_node(NodeKind::Function, name, "Add and subtract.", 0., 0.)
            .unwrap();
        graph
            .edit_node(
                id,
                NodeEdit {
                    blueprint: Some(Some(definition())),
                    ..NodeEdit::default()
                },
            )
            .unwrap();
        id
    }

    fn assert_size(graph: &Graph) {
        let compact = serde_json::to_string(graph).unwrap().len() + 1;
        let pretty = serde_json::to_string_pretty(graph).unwrap().len() + 1;
        assert_eq!(compact, graph.encoded_len);
        assert_eq!(compact + budget::pretty_overhead(graph), pretty);
        let json = graph.to_json().unwrap();
        assert_eq!(pretty, json.len());
        assert_eq!(graph, &Graph::from_json(&json).unwrap());
    }

    #[test]
    fn parallel_named_wires_compile_and_round_trip() {
        let mut graph = Graph::new();
        let first = add(&mut graph, "First");
        let second = add(&mut graph, "Second");
        let ordinary = graph
            .add_node(NodeKind::Note, "Check", "Verify.", 0., 0.)
            .unwrap();
        let default = graph.connect(first, second).unwrap();
        let other = graph
            .connect_ports(first, Some("diff".into()), second, Some("b".into()))
            .unwrap();
        graph.connect(second, ordinary).unwrap();
        assert_size(&graph);

        let brief = graph.compile().unwrap();
        assert_eq!(brief.node_order, [first, second, ordinary]);
        assert!(
            brief
                .markdown
                .contains("Node 1 output `sum` → Node 2 input `a`")
        );
        assert!(
            brief
                .markdown
                .contains("Node 1 output `diff` → Node 2 input `b`")
        );
        assert!(brief.markdown.contains("Node 2 output `sum` → Node 3\n"));
        assert!(brief.markdown.contains("Inputs: `a`, `b`"));
        assert!(brief.markdown.contains("Outputs: `sum`, `diff`"));
        assert_eq!(brief.markdown.matches("return function(input)").count(), 2);
        assert!(!brief.markdown.contains("depends on 1, 1"));
        let saved = graph.clone();
        assert!(graph.connect(first, second).is_err());
        assert!(
            graph
                .connect(second, first)
                .unwrap_err()
                .to_string()
                .contains("cycle")
        );
        assert!(
            graph
                .connect_ports(first, Some("sum".into()), second, Some("b".into()))
                .is_err()
        );
        assert!(
            graph
                .connect_ports(first, None, second, Some("a".into()))
                .is_err()
        );
        assert!(
            graph
                .connect_ports(first, Some("missing".into()), second, Some("a".into()))
                .is_err()
        );
        assert!(
            graph
                .connect_ports(ordinary, Some("sum".into()), first, Some("a".into()))
                .is_err()
        );
        assert_eq!(saved, graph);

        let mut renamed = definition();
        renamed.inputs[1] = "c".into();
        renamed.code.push_str("\n-- \"quoted\" \\ 😀 \t");
        let edit = NodeEdit {
            blueprint: Some(Some(renamed)),
            ..Default::default()
        };
        assert!(
            graph
                .edit_node(second, edit.clone())
                .unwrap_err()
                .to_string()
                .contains("Disconnect")
        );
        assert_eq!(saved, graph);
        graph.disconnect(other).unwrap();
        graph.edit_node(second, edit).unwrap();
        assert_size(&graph);
        graph.disconnect(default).unwrap();
        graph
            .edit_node(
                first,
                NodeEdit {
                    blueprint: Some(None),
                    ..Default::default()
                },
            )
            .unwrap();
        graph.connect(first, second).unwrap();
        assert_size(&graph);
        graph.remove_node(second).unwrap();
        assert_size(&graph);
    }

    #[test]
    fn instance_literals_survive_wiring_and_stay_out_of_prompts() {
        use crate::{agent::Access, graph::Node, workflow};
        use std::collections::BTreeMap;
        let mut graph = Graph::new();
        let source = add(&mut graph, "First");
        let target = add(&mut graph, "Second");
        assert!(!graph.to_json().unwrap().contains("input_values"));
        let values = BTreeMap::from([
            ("a".into(), "private_literal\n\t\"\\😀 {{unused}}".into()),
            ("b".into(), "x".repeat(Node::MAX_INPUT_VALUE_BYTES)),
        ]);
        graph
            .edit_node(
                target,
                NodeEdit {
                    input_values: Some(values.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
        let wire = graph.connect(source, target).unwrap();
        assert_size(&graph);
        assert_eq!(graph.node(target).unwrap().input_values, values);
        assert!(graph.node(source).unwrap().input_values.is_empty());
        assert!(
            !graph
                .compile()
                .unwrap()
                .markdown
                .contains("private_literal")
        );
        let prepared =
            workflow::prepare(&graph, Some(target), &BTreeMap::new(), Access::Ask).unwrap();
        assert!(!prepared.prompt.contains("private_literal"));
        graph.disconnect(wire).unwrap();
        assert_eq!(graph.node(target).unwrap().input_values, values);

        let mut updated = definition();
        updated.inputs[1] = "renamed".into();
        graph
            .edit_node(
                target,
                NodeEdit {
                    blueprint: Some(Some(updated)),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            graph.node(target).unwrap().input_values,
            BTreeMap::from([("a".into(), values["a"].clone())])
        );
        assert_size(&graph);
        graph
            .edit_node(
                target,
                NodeEdit {
                    blueprint: Some(None),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(graph.node(target).unwrap().input_values.is_empty());
        assert_size(&graph);
    }

    #[test]
    fn invalid_literals_fail_atomically_and_are_bounded_on_import() {
        use crate::graph::Node;
        use std::collections::BTreeMap;
        let mut graph = Graph::new();
        let id = add(&mut graph, "Test");
        let ordinary = graph
            .add_node(NodeKind::Function, "Ordinary", "No ports.", 0., 0.)
            .unwrap();
        let saved = graph.clone();
        for (target, key, value) in [
            (ordinary, "a", "1".to_owned()),
            (id, "unknown", "2".to_owned()),
            (id, "a", "x".repeat(Node::MAX_INPUT_VALUE_BYTES + 1)),
        ] {
            let edit = NodeEdit {
                title: Some("Should not change".into()),
                input_values: Some(BTreeMap::from([(key.into(), value)])),
                ..Default::default()
            };
            assert!(graph.edit_node(target, edit).is_err());
            assert_eq!(graph, saved);
        }

        let json = serde_json::to_string(&graph).unwrap();
        for (map, error) in [
            (r#"{"a":"1","a":"2"}"#.to_owned(), "duplicate input value"),
            (
                r#"{"a":"","b":"","c":"","d":"","e":"","f":"","g":""}"#.to_owned(),
                "too many input values",
            ),
            (r#"{"missing":"1"}"#.to_owned(), "no matching port"),
            (
                format!(
                    r#"{{"a":"{}"}}"#,
                    "x".repeat(Node::MAX_INPUT_VALUE_BYTES + 1)
                ),
                "input value limit",
            ),
            (
                format!(r#"{{"{}":"1"}}"#, "x".repeat(Blueprint::MAX_PIN_LEN + 1)),
                "port name limit",
            ),
        ] {
            let invalid = json.replacen(
                r#""blueprint":"#,
                &format!(r#""input_values":{map},"blueprint":"#),
                1,
            );
            let err = Graph::from_json(&invalid).unwrap_err().to_string();
            assert!(err.contains(error), "{err}");
        }
    }

    #[test]
    fn definition_limits_and_invalid_imports() {
        let mut bp = definition();
        for bad in [
            "",
            "0a",
            "a b",
            "é",
            "a.",
            "b",
            &"x".repeat(Blueprint::MAX_PIN_LEN + 1),
        ] {
            bp.inputs[0] = bad.into();
            assert!(bp.validate().is_err(), "accepted {bad}");
        }
        bp.inputs = vec![];
        bp.outputs = vec![];
        bp.code = "x".repeat(Blueprint::MAX_CODE_BYTES);
        bp.validate().unwrap();
        bp.code.push('x');
        assert!(bp.validate().is_err());
        bp.code = " \t".into();
        assert!(bp.validate().is_err());
        bp.code = "x\0".into();
        assert!(bp.validate().is_err());

        let mut graph = Graph::new();
        let first = add(&mut graph, "First");
        let second = add(&mut graph, "Second");
        graph.connect(first, second).unwrap();
        graph
            .connect_ports(first, Some("diff".into()), second, Some("b".into()))
            .unwrap();
        let json = serde_json::to_value(&graph).unwrap();
        for (path, value) in [
            ("/nodes/0/kind", serde_json::json!("note")),
            (
                "/nodes/0/blueprint/inputs",
                serde_json::json!(["a", "b", "c", "d", "e", "f", "g"]),
            ),
            (
                "/nodes/0/blueprint/code",
                serde_json::json!("x".repeat(Blueprint::MAX_CODE_BYTES + 1)),
            ),
            ("/edges/0/input", serde_json::json!("b")),
            (
                "/edges/0/input",
                serde_json::json!("x".repeat(Blueprint::MAX_PIN_LEN + 1)),
            ),
            ("/edges/0/output", serde_json::json!("unknown")),
            ("/edges/0/output", serde_json::Value::Null),
        ] {
            let mut malformed = json.clone();
            *malformed.pointer_mut(path).unwrap() = value;
            assert!(
                Graph::from_json(&malformed.to_string()).is_err(),
                "accepted {path}"
            );
        }
        assert!(
            graph
                .edit_node(
                    first,
                    NodeEdit {
                        kind: Some(NodeKind::Note),
                        ..Default::default()
                    }
                )
                .is_err()
        );
        assert_eq!(serde_json::to_value(&graph).unwrap(), json);
    }
}

//! Reusable definitions live outside any one workspace. Placed nodes are copies.
use super::*;
use crate::graph::Blueprint;

const LIMIT: usize = 8 * 1024 * 1024;
const FILE: &str = "nodes.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeTemplate {
    pub title: String,
    pub description: String,
    pub blueprint: Blueprint,
}

impl NodeTemplate {
    pub fn validate_fields(&self) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.chars().any(char::is_control)
            || self.title.len() > 256
        {
            bail!("Give the node a single-line name of up to 256 bytes.");
        }
        if self.description.trim().is_empty()
            || self.description.contains('\0')
            || self.description.len() > 16384
        {
            bail!("Describe what the node does in up to 16 KiB of text.");
        }
        self.blueprint.validate_ports()
    }

    /// Parse only text. No top-level statements or functions are executed,
    /// including when the source came from an imported graph or model.
    pub fn check_source(&self) -> Result<()> {
        self.validate_fields()?;
        self.blueprint.validate()?;
        let source = self.blueprint.code.trim();
        if !source.starts_with("return function(input)") || !source.ends_with("end") {
            bail!("Start with ‘return function(input)’ and close the function with ‘end’.");
        }
        mlua::Lua::new()
            .load(source)
            .set_name("node")
            .set_mode(mlua::ChunkMode::Text)
            .into_function()
            .map_err(|error| anyhow!("LuaJIT {error}"))?;
        Ok(())
    }
}

impl Store {
    pub fn node_templates(&self) -> Result<Vec<NodeTemplate>> {
        let items = read_optional_json::<Vec<NodeTemplate>>(&self.root.join(FILE), LIMIT)?
            .unwrap_or_default();
        let mut names = std::collections::HashSet::new();
        for item in &items {
            item.validate_fields()?;
            item.blueprint.validate()?;
            if !names.insert(item.title.to_lowercase()) {
                bail!("Two saved nodes share the name “{}”.", item.title);
            }
        }
        Ok(items)
    }

    /// Compare the previous value under the same lock as the write, so two
    /// running instances cannot clobber each other's library changes.
    pub fn update_node_template(
        &self,
        old: Option<&NodeTemplate>,
        new: Option<&NodeTemplate>,
    ) -> Result<Vec<NodeTemplate>> {
        if let Some(item) = new {
            item.check_source()?;
        }
        let _lock = lock_file_exclusive(&self.root.join("nodes.lock"))?;
        let mut items = self.node_templates()?;
        if let Some(old) = old {
            let index = items.iter().position(|item| item == old).ok_or_else(|| {
                anyhow!("This saved node changed. Reopen the library and try again.")
            })?;
            items.remove(index);
        }
        if let Some(item) = new {
            if items
                .iter()
                .any(|x| x.title.to_lowercase() == item.title.to_lowercase())
            {
                bail!("That name is already saved. Give this version a new name.");
            }
            items.insert(0, item.clone());
        }
        write_state_json(
            &self.root.join(FILE),
            &items,
            LIMIT,
            "node library",
            "Remove unused saved nodes before retrying.",
        )?;
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> NodeTemplate {
        NodeTemplate {
            title: "Double".into(),
            description: "Double a value".into(),
            blueprint: Blueprint {
                inputs: vec!["value".into()],
                outputs: vec!["result".into()],
                code: "return function(input) return { result = input.value * 2 } end".into(),
            },
        }
    }
    #[test]
    fn shared_library_survives_restart_rejects_conflicts_and_removes_only_the_requested_item() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(dir.path()).unwrap();
        let node = sample();
        store.update_node_template(None, Some(&node)).unwrap();
        let store = Store::open_at(dir.path()).unwrap();
        assert_eq!(store.node_templates().unwrap(), vec![node.clone()]);
        assert!(store.update_node_template(None, Some(&node)).is_err());
        let mut renamed = node.clone();
        renamed.title = "Twice".into();
        store
            .update_node_template(Some(&node), Some(&renamed))
            .unwrap();
        assert!(store.update_node_template(Some(&node), None).is_err());
        assert!(
            store
                .update_node_template(Some(&renamed), None)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn validates_luajit_text_without_running_it() {
        let mut node = sample();
        node.check_source().unwrap();
        node.blueprint.code = "return function(input) error('do not call') end".into();
        node.check_source().unwrap();
        node.blueprint.code = "return function(input) return { result = } end".into();
        assert!(node.check_source().is_err());
    }
}

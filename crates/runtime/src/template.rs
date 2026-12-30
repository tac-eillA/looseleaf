use crate::graph::Blueprint;
use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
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

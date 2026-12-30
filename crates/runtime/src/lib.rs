//! Local Lua execution, reading templates and process-wide run tracking.

use looseleaf_domain::graph;
mod template;
pub use template::NodeTemplate;
pub mod execution;
pub mod lifecycle;
pub mod reading;

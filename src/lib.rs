//! Compatibility facade for the desktop package and integration tests.
pub use looseleaf_agents::{agent, proposal, supervision_git};
pub use looseleaf_domain::{disk, gesture, graph, private_temp};
pub use looseleaf_editor::{capture, design, icons};
pub use looseleaf_storage::{canvases, recording, speech, store};
pub use looseleaf_workflow as workflow;
pub mod updates;

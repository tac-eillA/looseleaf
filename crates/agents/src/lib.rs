//! Provider adapters, supervised Git operations and tool-free graph proposals.

#[cfg(test)]
use looseleaf_domain::disk;
use looseleaf_domain::{graph, private_temp};
pub mod agent;
pub mod proposal;
pub mod supervision_git;

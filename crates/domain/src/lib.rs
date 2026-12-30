//! Graph invariants, shared request values and atomic file primitives.

/// Permission profile for a run.
///
/// `Ask` is read-only: no shell and no writes. `Build` explicitly authorizes
/// tools inside the trusted workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    Ask,
    Build,
}

/// An inline image attached to a prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

pub mod disk;
pub mod gesture;
pub mod graph;
pub mod private_temp;

//! What the stack holds, the same on both sides: the environment manifests,
//! a domain name for every piece of software, the source behind each, and what
//! rests on what.

pub(crate) mod graph;
pub(crate) mod manifest;
pub(crate) mod names;
pub(crate) mod source;
pub(crate) mod steps;

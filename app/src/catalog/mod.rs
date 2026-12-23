//! What the stack holds, the same on both sides: the environment manifests,
//! a domain name for every piece of software, and the source behind each.

pub(crate) mod manifest;
pub(crate) mod names;
pub(crate) mod source;
pub(crate) mod steps;

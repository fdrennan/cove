//! The editor's knowledge of what is being written: languages by file
//! (syntax), completion (edcomplete) and the keys that depend on the language
//! (editkeys), and its extra cursors (multi).

pub(crate) mod edcomplete;
pub(crate) mod editkeys;
pub(crate) mod multi;
pub(crate) mod syntax;
pub(crate) mod vim;

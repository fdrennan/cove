//! What a project is, the same on both sides: its `.cove/` layout, what it
//! can start as, finding in its files, and reading its diffs. No drawing and no machine access
//! here; the UI and the host both read it.

// Server-side but for TYPES, which the Settings tab's Type menu reads.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) mod dotcove;
pub(crate) mod agent_keep;
// The picker reads names; the host starts them.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) mod agents;
pub(crate) mod appfile;
pub(crate) mod cron;
pub(crate) mod diff;
pub(crate) mod find;
pub(crate) mod library;
pub(crate) mod manuscript;
pub(crate) mod models;
pub(crate) mod modes;
pub(crate) mod outline;
pub(crate) mod prose;
pub(crate) mod qmd;
pub(crate) mod rcall;
pub(crate) mod starters;

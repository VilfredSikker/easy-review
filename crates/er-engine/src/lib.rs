#![deny(
    clippy::print_stdout,
    reason = "the engine runs under the TUI's alternate screen and inside the desktop app, so a print to stdout paints over the TUI; report through a Result"
)]

pub mod ai;
pub mod copy_text;
pub use er_agent::agent_log;
pub use er_github::gh_stack;
pub mod git;
pub use er_agent::jobs;
pub use er_core::navigation;
pub use er_github as github;
pub use er_github::ports;
pub mod pr_open_entry;
pub mod projects_pins;
pub mod storage;
pub mod store_registry;
pub mod tab_identity;
pub use er_core::task_target;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

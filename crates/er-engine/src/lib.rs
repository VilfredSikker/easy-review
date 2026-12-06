// The engine runs under the TUI's alternate screen and inside the desktop app,
// so a print to stdout paints over the TUI. Report through dev_log or a Result.
#![deny(clippy::print_stdout)]

pub use er_git::checkout;
pub mod ai;
pub mod arena;
pub mod config;
pub mod copy_text;
pub use config::{
    apply_config_field, config_hub_items_for_scope, ConfigFieldValue, ConfigHubFieldDto,
    SettingsScope,
};
pub use er_agent::agent_log;
pub mod agent_prompt;
pub mod agent_runtime;
pub mod annotations;
pub mod dev_log;
pub mod diff_fetch;
pub mod diff_load;
pub use er_agent::env_path;
pub mod file_rows;
pub use er_core::filter;
pub mod first_launch;
pub mod shell_command;
pub use er_github::actions as gh_pr_actions;
mod env_var;
pub use er_github::gh_stack;
pub mod git;
pub use er_github as github;
pub mod github_post;
pub mod github_post_session;
pub mod history;
pub mod job_commit;
mod job_merge;
pub mod job_staging;
pub use er_agent::jobs;
mod legacy_projects;
pub mod model_discovery;
pub use er_core::navigation;
pub mod paths;
pub use er_github::ports;
pub mod pr_open_cache;
pub mod pr_open_entry;
pub mod preview_key;
pub mod preview_read;
pub mod projects_pins;
pub mod release_update;
pub mod remote_pr_open_cache;
pub mod review_export;
pub mod review_flow_driver;
pub mod session_store;
pub mod sidecar_upload;
pub mod stage_job;
pub mod storage;
pub mod store_registry;
pub mod sync;
pub mod tab_identity;
pub mod tab_key;
pub use tab_key::TabKey;
pub mod tabs_record;
pub use er_core::task_target;
pub use er_core::visible_files;
#[cfg(feature = "watch")]
pub mod watch;
pub mod workflow_recovery;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use paths::ErRoot;

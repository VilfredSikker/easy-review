//! The resource host: each `ResourceKey` answered from its one owner.
//!
//! The owners are the app registry (`tabs`), the workspace actors through
//! `ServiceHost`, the settings actor and the desktop's own owners; each
//! resource joins the dispatch below when its entry lands. A read answers from
//! what the owner last published and never waits on an actor's queue
//! (ADR 0067). Every module here takes `DesktopState`.

pub mod activity;
pub mod ai_asks;
pub mod annotation_writes;
pub mod annotations;
pub mod arch;
pub mod arena;
pub mod browser_annotation_writes;
pub mod browser_annotations;
pub mod browser_drafts;
pub mod commands;
pub(crate) mod content_routes;
pub mod diff;
pub mod flows;
mod github_status_key;
pub mod github_writes;
mod host;
pub mod hunks;
pub mod jobs;
pub mod knowledge;
pub mod log;
pub mod memory;
pub mod notice;
pub mod pending_reviews;
pub mod pr;
pub mod pr_open_freshness;
pub mod preview;
pub mod relay;
pub mod repo_findings;
pub mod repo_head;
pub mod reviewed;
pub mod routed;
pub mod runs;
pub mod send;
pub mod session;
pub mod setup;
pub(crate) mod tab_open;
pub mod tabs;
pub mod tick;

pub use host::{fetch, fetch_all, send, version, watched, Watched};

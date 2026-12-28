use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use er_agent::script_run::{
    find_runtime, install_script, run_script, script_sha, RunDir, ScriptError, ScriptLimits,
    ScriptRuntime,
};
use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger,
};
use er_core::arch_map::{ArchMapError, ArchRun, ArchSource};
use er_core::clock;
use er_git::Git;
use er_store::kinds::repo_txn::with_repo_lock;
use er_store::ArtifactStore;

use crate::activity::journal_in;

pub mod exception;
mod queue;
pub mod resource;

pub use queue::ArchQueue;

pub const EXTRACTOR: &str = include_str!("../../../tools/er-arch-map/er-arch-extract.mjs");
const EXTRACTOR_FILE: &str = "er-arch-extract.mjs";
const OUT_FILE: &str = "map.er-arch.json";
const MODEL_FILE: &str = "architecture.json";
pub const TIMEOUT: Duration = Duration::from_secs(60);
pub const MAX_MAP_BYTES: u64 = 8_000_000;
pub const MAX_LOG_BYTES: u64 = 1_000_000;
pub const IMPORT_ACTION: &str = "import_arch";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchStored {
    pub commit: String,
    pub extractor: String,
    pub warnings: usize,
    pub missed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Extracted {
    Stored(ArchStored),
    Cached { commit: String, extractor: String },
    RuntimeMissing,
}

#[derive(Debug, Clone, Copy)]
pub struct ChangeAt<'a> {
    pub head: &'a str,
    pub merge_base: &'a str,
    pub model: &'a [u8],
}

#[derive(Debug)]
pub enum ArchError {
    NotGithub(String),
    NoHead(String),
    Install(String),
    Script(ScriptError),
    Invalid(ArchMapError),
    Store(String),
}

impl std::fmt::Display for ArchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotGithub(remote) => write!(
                f,
                "er Map needs a GitHub repository, not {}",
                er_core::agent_text::shown(remote)
            ),
            Self::NoHead(root) => write!(
                f,
                "The default branch of {} could not be found",
                er_core::agent_text::shown(root)
            ),
            Self::Install(error) => write!(f, "The extractor could not be set up: {error}"),
            Self::Script(error) => write!(f, "The extractor failed: {error}"),
            Self::Invalid(error) => write!(f, "The map was not stored: {error}"),
            Self::Store(error) => write!(f, "The map could not be stored: {error}"),
        }
    }
}

impl std::error::Error for ArchError {}

#[derive(Debug, Clone)]
pub struct ArchRunner {
    home: PathBuf,
    path_env: OsString,
    limits: ScriptLimits,
}

impl ArchRunner {
    pub fn new() -> Self {
        Self::with(
            er_store::root::storage_root()
                .join("tools")
                .join("er-arch-extract"),
            std::env::var_os("PATH").unwrap_or_default(),
            ScriptLimits {
                timeout: TIMEOUT,
                max_output: MAX_LOG_BYTES,
            },
        )
    }

    pub fn on_path(home: PathBuf, path_env: OsString) -> Self {
        Self::with(
            home,
            path_env,
            ScriptLimits {
                timeout: TIMEOUT,
                max_output: MAX_LOG_BYTES,
            },
        )
    }

    pub fn with(home: PathBuf, path_env: OsString, limits: ScriptLimits) -> Self {
        Self {
            home,
            path_env,
            limits,
        }
    }

    pub fn runtime(&self) -> Option<ScriptRuntime> {
        find_runtime(&self.path_env)
    }

    pub fn extractor_sha() -> String {
        let sha = script_sha(EXTRACTOR.as_bytes());
        sha.get(..10).unwrap_or(&sha).to_string()
    }

    // ADR 0158
    pub fn extract_arch(
        &self,
        git: &dyn Git,
        store: &ArtifactStore,
        remote: &str,
        root: &str,
    ) -> Result<Extracted, ArchError> {
        let head = crate::repo_marks::read_head(git, root, None)
            .ok_or_else(|| ArchError::NoHead(root.to_string()))?;
        self.extract_arch_at(store, remote, root, &head.sha)
    }

    pub fn extract_arch_at(
        &self,
        store: &ArtifactStore,
        remote: &str,
        root: &str,
        commit: &str,
    ) -> Result<Extracted, ArchError> {
        let slug = er_github::RepoSlug::parse(remote.trim())
            .ok_or_else(|| ArchError::NotGithub(remote.to_string()))?;
        let extractor = Self::extractor_sha();
        let cached = er_store::kinds::arch_map::load_arch_map(&slug.owner, &slug.repo, store)
            .is_some_and(|cache| cache.find(commit, &extractor).is_some());
        if cached {
            return Ok(Extracted::Cached {
                commit: commit.to_string(),
                extractor,
            });
        }
        let Some(runtime) = self.runtime() else {
            return Ok(Extracted::RuntimeMissing);
        };
        let trigger = ActivityTrigger::MapExtract {
            commit: commit.to_string(),
        };
        let run = self.run(&runtime, root, commit).and_then(|text| {
            ArchRun::parse(&text, ArchSource::Extract, clock::now_rfc3339())
                .and_then(|run| run.expect_commit(commit))
                .map_err(ArchError::Invalid)
        });
        match run {
            Ok(run) => store_run(
                store,
                &slug.owner,
                &slug.repo,
                run,
                "map_extracted",
                trigger,
            )
            .map(Extracted::Stored),
            Err(error) => {
                journal_failure(store, &slug.owner, &slug.repo, trigger);
                Err(error)
            }
        }
    }

    pub fn extract_change(
        &self,
        root: &str,
        at: ChangeAt<'_>,
    ) -> Result<Option<String>, ArchError> {
        let Some(runtime) = self.runtime() else {
            return Ok(None);
        };
        self.run_with(&runtime, root, at.head, Some(at)).map(Some)
    }

    pub fn extract_unstored(&self, root: &str, commit: &str) -> Result<Option<String>, ArchError> {
        let Some(runtime) = self.runtime() else {
            return Ok(None);
        };
        self.run(&runtime, root, commit).map(Some)
    }

    fn run(&self, runtime: &ScriptRuntime, root: &str, commit: &str) -> Result<String, ArchError> {
        self.run_with(runtime, root, commit, None)
    }

    fn run_with(
        &self,
        runtime: &ScriptRuntime,
        root: &str,
        commit: &str,
        change: Option<ChangeAt<'_>>,
    ) -> Result<String, ArchError> {
        let install = |error: std::io::Error| ArchError::Install(error.to_string());
        let home =
            install_script(&self.home, EXTRACTOR_FILE, EXTRACTOR.as_bytes()).map_err(install)?;
        let dir = RunDir::new(&home).map_err(install)?;
        let mut args = vec![
            OsString::from(root),
            OsString::from("--rev"),
            OsString::from(commit),
            OsString::from("-o"),
            dir.path().join(OUT_FILE).into_os_string(),
        ];
        if let Some(change) = change {
            let model = dir.write(MODEL_FILE, change.model).map_err(install)?;
            args.extend([
                OsString::from("--base"),
                OsString::from(change.merge_base),
                OsString::from("--model"),
                model.into_os_string(),
            ]);
        }
        run_script(runtime, &home, &args, &self.path_env, self.limits)
            .map_err(ArchError::Script)?;
        dir.read_capped(OUT_FILE, MAX_MAP_BYTES)
            .map_err(ArchError::Script)
    }
}

impl Default for ArchRunner {
    fn default() -> Self {
        Self::new()
    }
}

pub fn import_arch(
    store: &ArtifactStore,
    remote: &str,
    text: &str,
) -> Result<ArchStored, ArchError> {
    let slug = er_github::RepoSlug::parse(remote.trim())
        .ok_or_else(|| ArchError::NotGithub(remote.to_string()))?;
    if text.len() as u64 > MAX_MAP_BYTES {
        return Err(ArchError::Script(ScriptError::OutputTooLarge {
            limit: MAX_MAP_BYTES,
        }));
    }
    let run = ArchRun::parse(text, ArchSource::Import, clock::now_rfc3339())
        .map_err(ArchError::Invalid)?;
    let trigger = crate::activity::user(IMPORT_ACTION);
    store_run(store, &slug.owner, &slug.repo, run, "map_imported", trigger)
}

fn warnings_subject(warnings: usize) -> String {
    format!("warnings:{warnings}")
}

fn store_run(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
    run: ArchRun,
    kind: &str,
    trigger: ActivityTrigger,
) -> Result<ArchStored, ArchError> {
    let stored = ArchStored {
        commit: run.commit.clone(),
        extractor: run.extractor.clone(),
        warnings: run.warnings,
        missed: None,
    };
    let entry = ActivityEntry::new(
        ActivityArea::Map,
        ActivityChange::new(kind, vec![warnings_subject(run.warnings)]),
        trigger.clone(),
        ActivityResult::Applied,
    );
    let parts = crate::knowledge::parts::part_routes(&run.map);
    let missed = with_repo_lock(store, owner, repo, |txn| {
        txn.store_arch_run(run)?;
        let missed = journal_in(txn, entry);
        let followed = parts
            .as_ref()
            .and_then(|parts| crate::knowledge::parts::follow_in(txn, parts, trigger));
        Ok::<_, anyhow::Error>(missed.or(followed))
    })
    .map_err(|error| ArchError::Store(format!("{error:#}")))?;
    Ok(ArchStored { missed, ..stored })
}

fn journal_failure(store: &ArtifactStore, owner: &str, repo: &str, trigger: ActivityTrigger) {
    let entry = ActivityEntry::new(
        ActivityArea::Map,
        ActivityChange::new("map_extract_failed", Vec::new()),
        trigger,
        ActivityResult::Invalid,
    );
    let journaled = with_repo_lock(store, owner, repo, |txn| {
        Ok::<_, er_store::StoreError>(journal_in(txn, entry))
    });
    match journaled {
        Ok(None) => {}
        Ok(Some(missed)) => log::warn!("{missed}"),
        Err(error) => {
            log::warn!("The map extract failed and the journal did not record it: {error}");
        }
    }
}

#[cfg(test)]
mod tests;

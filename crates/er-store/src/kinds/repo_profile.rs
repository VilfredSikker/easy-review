use er_core::repo_profile::RepoProfile;
use er_core::slug::{repo_name, repo_storage_slug};

use crate::{
    ArtifactKey, ArtifactStore, Loaded, Scope, ScopeGuard, Slug, Unreadable, DEFAULT_LOCK_TIMEOUT,
};

fn profile_key(owner: &str, repo: &str) -> anyhow::Result<ArtifactKey<RepoProfile>> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    Ok(ArtifactKey::<RepoProfile>::new(
        Scope::Repo { repo: slug },
        (),
    )?)
}

fn repo_matches(owner: &str, repo: &str, stored: &str) -> bool {
    let Some((stored_owner, stored_repo)) = stored.split_once('/') else {
        return false;
    };
    repo_name(owner, repo) == repo_name(stored_owner, stored_repo)
}

pub fn load_repo_profile(owner: &str, repo: &str, store: &ArtifactStore) -> Option<RepoProfile> {
    let key = profile_key(owner, repo).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => {
            Some(stored.value)
        }
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProfileState {
    Absent,
    Found(RepoProfile),
    Unreadable(Unreadable),
    ForeignRepo(String),
}

pub fn read_repo_profile(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
) -> anyhow::Result<ProfileState> {
    let key = profile_key(owner, repo)?;
    Ok(match store.read(&key)? {
        Loaded::Absent => ProfileState::Absent,
        Loaded::Unreadable(reason) => ProfileState::Unreadable(reason),
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => {
            ProfileState::Found(stored.value)
        }
        Loaded::Found(stored) => ProfileState::ForeignRepo(stored.value.repo),
    })
}

pub fn store_repo_profile(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
    profile: RepoProfile,
) -> anyhow::Result<bool> {
    let key = profile_key(owner, repo)?;
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT)?;
    store_repo_profile_locked(store, &guard, owner, repo, profile)
}

pub(crate) fn store_repo_profile_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
    mut profile: RepoProfile,
) -> anyhow::Result<bool> {
    let key = profile_key(owner, repo)?;
    profile.repo = repo_name(owner, repo);
    if let Loaded::Found(stored) = store.read(&key)? {
        if !repo_matches(owner, repo, &stored.value.repo) {
            anyhow::bail!(
                "repo profile for {} holds repo {}; refusing to overwrite it",
                profile.repo,
                stored.value.repo
            );
        }
        profile.keep_unknown_from(&stored.value);
        if stored.value == profile {
            return Ok(false);
        }
    }
    store.write_durable_locked(guard, &key, &profile)?;
    Ok(true)
}

pub(crate) fn restore_repo_profile_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
    profile: Option<RepoProfile>,
) -> anyhow::Result<()> {
    let key = profile_key(owner, repo)?;
    match profile {
        Some(mut profile) => {
            profile.repo = repo_name(owner, repo);
            store.write_durable_locked(guard, &key, &profile)?;
        }
        None => store.delete_locked(guard, &key)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::repo_profile::{InstructionFile, InstructionKind, ProfileCommand};
    use std::time::Duration;

    fn profile() -> RepoProfile {
        RepoProfile {
            repo: String::new(),
            languages: vec!["Rust".into()],
            frameworks: vec!["Tokio".into()],
            build_commands: vec![ProfileCommand::new("cargo build", "Cargo.toml")],
            test_commands: vec![ProfileCommand::new("cargo test", "Cargo.toml")],
            instruction_files: vec![InstructionFile {
                path: "CLAUDE.md".into(),
                kind: InstructionKind::Claude,
                hash: "abc".into(),
                extra: serde_json::Map::new(),
            }],
            extra: serde_json::Map::new(),
        }
    }

    fn write_raw(store: &ArtifactStore, value: &RepoProfile) {
        let key = profile_key("acme", "widgets").unwrap();
        let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT).unwrap();
        store.write_durable_locked(&guard, &key, value).unwrap();
    }

    #[test]
    fn a_round_trip_writes_the_enveloped_kind_beside_memory() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        assert!(store_repo_profile("Acme", "Widgets.git", &store, profile()).unwrap());
        let loaded = load_repo_profile("acme", "widgets", &store).expect("reads back");
        assert_eq!(loaded.repo, "acme/widgets");
        assert_eq!(loaded.languages, ["Rust"]);
        let path = store.path(&profile_key("acme", "widgets").unwrap());
        assert_eq!(path.file_name().unwrap(), "repo-profile.json");
        assert_eq!(
            path.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
            repo_storage_slug("acme", "widgets")
        );
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw["kind"], "repo-profile");
        assert_eq!(raw["version"], 1);
        assert!(load_repo_profile("acme", "other", &store).is_none());
    }

    #[test]
    fn an_unchanged_profile_leaves_the_mtime_alone() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        assert!(store_repo_profile("acme", "widgets", &store, profile()).unwrap());
        let path = store.path(&profile_key("acme", "widgets").unwrap());
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(!store_repo_profile("acme", "widgets", &store, profile()).unwrap());
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );
        let mut changed = profile();
        changed.instruction_files[0].hash = "def".into();
        assert!(store_repo_profile("acme", "widgets", &store, changed).unwrap());
    }

    #[test]
    fn a_file_that_holds_another_repo_is_refused_and_reads_as_absent() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let mut theirs = profile();
        theirs.repo = "other/widgets".into();
        write_raw(&store, &theirs);
        let path = store.path(&profile_key("acme", "widgets").unwrap());
        let before = std::fs::read(&path).unwrap();
        assert!(load_repo_profile("acme", "widgets", &store).is_none());
        assert!(store_repo_profile("acme", "widgets", &store, profile()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn read_repo_profile_tells_absent_found_foreign_and_unreadable_apart() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        assert_eq!(
            read_repo_profile("acme", "widgets", &store).unwrap(),
            ProfileState::Absent
        );
        let mut mine = profile();
        mine.repo = "acme/widgets".into();
        write_raw(&store, &mine);
        assert!(matches!(
            read_repo_profile("acme", "widgets", &store).unwrap(),
            ProfileState::Found(_)
        ));
        let path = store.path(&profile_key("acme", "widgets").unwrap());
        let mut raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        raw["payload"]["repo"] = "other/widgets".into();
        std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
        assert_eq!(
            read_repo_profile("acme", "widgets", &store).unwrap(),
            ProfileState::ForeignRepo("other/widgets".into())
        );
        raw["version"] = 99.into();
        std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
        assert_eq!(
            read_repo_profile("acme", "widgets", &store).unwrap(),
            ProfileState::Unreadable(Unreadable::NewerVersion { found: 99 })
        );
        std::fs::write(&path, b"{not json").unwrap();
        assert!(matches!(
            read_repo_profile("acme", "widgets", &store).unwrap(),
            ProfileState::Unreadable(Unreadable::Malformed(_))
        ));
    }

    #[test]
    fn a_rescan_keeps_what_a_newer_writer_added() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let newer: RepoProfile = serde_json::from_value(serde_json::json!({
            "repo": "acme/widgets",
            "languages": ["Rust"],
            "frameworks": ["Tokio"],
            "build_commands": [{"command": "cargo build", "source": "Cargo.toml"}],
            "test_commands": [{"command": "cargo test", "source": "Cargo.toml"}],
            "instruction_files": [
                {"path": "CLAUDE.md", "kind": "claude", "hash": "abc", "lines": 3}
            ],
            "licenses": ["MIT"]
        }))
        .unwrap();
        write_raw(&store, &newer);
        assert!(!store_repo_profile("acme", "widgets", &store, profile()).unwrap());
        let mut changed = profile();
        changed.languages.push("Go".into());
        assert!(store_repo_profile("acme", "widgets", &store, changed).unwrap());
        let raw: serde_json::Value = serde_json::from_slice(
            &std::fs::read(store.path(&profile_key("acme", "widgets").unwrap())).unwrap(),
        )
        .unwrap();
        assert_eq!(raw["payload"]["licenses"], serde_json::json!(["MIT"]));
        assert_eq!(raw["payload"]["instruction_files"][0]["lines"], 3);
    }
}

use er_core::repo_profile::{
    assemble, content_hash, plan_scan, setup_staleness, InstructionFile, RepoProfile, ScanPlan,
    SetupStaleness, MAX_FILE_BYTES, TREE_LISTING_MAX_BYTES,
};
use er_core::slug::repo_name;
use er_git::Git;
use er_store::kinds::repo_profile::{read_repo_profile, ProfileState};
use er_store::{ArtifactStore, Unreadable};
use std::collections::BTreeMap;

pub struct ProfileSource<'a> {
    pub repo_root: &'a str,
    pub rev: &'a str,
    pub owner: &'a str,
    pub repo: &'a str,
}

fn read_at(source: &ProfileSource<'_>, git: &dyn Git, path: &str) -> anyhow::Result<Vec<u8>> {
    git.read_blob(
        source.repo_root,
        &format!("{}:{path}", source.rev),
        usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX),
    )
    .map_err(|error| anyhow::anyhow!("{path} could not be read at {}: {error}", source.rev))
}

fn list_plan(git: &dyn Git, source: &ProfileSource<'_>) -> anyhow::Result<ScanPlan> {
    let files = git.regular_files_at(source.repo_root, source.rev, TREE_LISTING_MAX_BYTES)?;
    Ok(plan_scan(
        files.iter().map(|file| (file.path.as_str(), file.size)),
    ))
}

fn hash_instruction_files(
    git: &dyn Git,
    source: &ProfileSource<'_>,
    plan: &ScanPlan,
    budget: usize,
) -> anyhow::Result<HashedFiles> {
    let mut kept = BTreeMap::new();
    let mut room = budget;
    let files = plan
        .instructions
        .iter()
        .map(|(path, kind)| {
            let bytes = read_at(source, git, path)?;
            let hash = content_hash(&bytes);
            if bytes.len() <= room {
                room -= bytes.len();
                kept.insert(path.clone(), bytes);
            }
            Ok(InstructionFile {
                path: path.clone(),
                kind: kind.clone(),
                hash,
                extra: serde_json::Map::new(),
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(HashedFiles { files, kept })
}

struct HashedFiles {
    files: Vec<InstructionFile>,
    kept: BTreeMap<String, Vec<u8>>,
}

pub struct ScannedRepo {
    pub profile: RepoProfile,
    pub instruction_texts: BTreeMap<String, Vec<u8>>,
}

pub fn scan_repo_profile(git: &dyn Git, source: &ProfileSource<'_>) -> anyhow::Result<RepoProfile> {
    Ok(scan_repo_with_texts(git, source, 0)?.profile)
}

pub fn scan_repo_with_texts(
    git: &dyn Git,
    source: &ProfileSource<'_>,
    text_budget: usize,
) -> anyhow::Result<ScannedRepo> {
    let plan = list_plan(git, source)?;
    let mut texts = BTreeMap::new();
    for (path, _) in &plan.manifests {
        if let Ok(text) = String::from_utf8(read_at(source, git, path)?) {
            texts.insert(path.clone(), text);
        }
    }
    let hashed = hash_instruction_files(git, source, &plan, text_budget)?;
    let (instruction_files, instruction_texts) = (hashed.files, hashed.kept);
    Ok(ScannedRepo {
        profile: assemble(
            repo_name(source.owner, source.repo),
            &plan,
            &texts,
            instruction_files,
        ),
        instruction_texts,
    })
}

pub fn repo_setup_staleness(
    git: &dyn Git,
    store: &ArtifactStore,
    source: &ProfileSource<'_>,
) -> anyhow::Result<SetupStaleness> {
    let Some(stored) = stored_profile(store, source)? else {
        return Ok(SetupStaleness::NeverSetUp);
    };
    let current = instruction_files_now(git, source)?;
    Ok(setup_staleness(Some(&stored), &current))
}

pub(crate) fn instruction_files_now(
    git: &dyn Git,
    source: &ProfileSource<'_>,
) -> anyhow::Result<Vec<InstructionFile>> {
    let plan = list_plan(git, source)?;
    Ok(hash_instruction_files(git, source, &plan, 0)?.files)
}

pub(crate) fn stored_profile(
    store: &ArtifactStore,
    source: &ProfileSource<'_>,
) -> anyhow::Result<Option<RepoProfile>> {
    match read_repo_profile(source.owner, source.repo, store)? {
        ProfileState::Absent | ProfileState::Unreadable(Unreadable::Malformed(_)) => Ok(None),
        ProfileState::Found(stored) => Ok(Some(stored)),
        ProfileState::Unreadable(reason) => {
            anyhow::bail!("the stored repo profile cannot be read: {reason:?}")
        }
        ProfileState::ForeignRepo(held) => {
            if held.contains('/') {
                anyhow::bail!("the stored repo profile belongs to {held}")
            }
            anyhow::bail!("the stored repo profile names no repository ({held:?})")
        }
    }
}

#[cfg(test)]
pub fn scan_and_store_repo_profile(
    git: &dyn Git,
    store: &ArtifactStore,
    source: &ProfileSource<'_>,
) -> anyhow::Result<bool> {
    let profile = scan_repo_profile(git, source)?;
    er_store::kinds::repo_profile::store_repo_profile(source.owner, source.repo, store, profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::repo_profile::InstructionKind;
    use er_git::CliGit;
    use std::path::Path;
    use std::process::Command;

    fn git(root: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(root)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn write(root: &Path, path: &str, text: &str) {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"]);
        write(
            root,
            "Cargo.toml",
            "[workspace]\n[workspace.dependencies]\naxum = \"0.7\"\n",
        );
        write(root, "justfile", "test:\n    cargo test\n");
        write(root, "CLAUDE.md", "committed rules");
        write(root, "docs/adr/0001-why.md", "because");
        write(root, ".cursor/rules/style.mdc", "style");
        write(
            root,
            "node_modules/pkg/package.json",
            "{\"scripts\":{\"build\":\"x\"}}",
        );
        git(root, &["add", "-A", "-f"]);
        git(root, &["commit", "-q", "-m", "base"]);
        dir
    }

    fn source(root: &Path) -> ProfileSource<'_> {
        ProfileSource {
            repo_root: root.to_str().unwrap(),
            rev: "main",
            owner: "acme",
            repo: "widgets",
        }
    }

    #[test]
    fn the_scan_reads_the_branch_not_the_working_tree() {
        let dir = fixture();
        let root = dir.path();
        write(root, "CLAUDE.md", "edited in the working tree");
        write(root, "AGENTS.md", "untracked");
        write(root, "package.json", "{\"scripts\":{\"build\":\"x\"}}");
        let profile = scan_repo_profile(&CliGit, &source(root)).unwrap();
        assert_eq!(profile.repo, "acme/widgets");
        assert_eq!(profile.languages, ["Rust"]);
        assert_eq!(profile.frameworks, ["Axum"]);
        let build: Vec<&str> = profile
            .build_commands
            .iter()
            .map(|c| c.command.as_str())
            .collect();
        assert_eq!(build, ["cargo build"]);
        let test: Vec<&str> = profile
            .test_commands
            .iter()
            .map(|c| c.command.as_str())
            .collect();
        assert_eq!(test, ["cargo test", "just test"]);
        let files: Vec<(&str, &InstructionKind, &str)> = profile
            .instruction_files
            .iter()
            .map(|f| (f.path.as_str(), &f.kind, f.hash.as_str()))
            .collect();
        assert_eq!(
            files,
            [
                (
                    ".cursor/rules/style.mdc",
                    &InstructionKind::CursorRule,
                    content_hash(b"style").as_str()
                ),
                (
                    "CLAUDE.md",
                    &InstructionKind::Claude,
                    content_hash(b"committed rules").as_str()
                ),
                (
                    "docs/adr/0001-why.md",
                    &InstructionKind::Adr,
                    content_hash(b"because").as_str()
                ),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_committed_symlink_is_not_followed() {
        let dir = fixture();
        let root = dir.path();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "secret.md", "outside the repo");
        std::os::unix::fs::symlink(outside.path().join("secret.md"), root.join("AGENTS.md"))
            .unwrap();
        git(root, &["add", "AGENTS.md"]);
        git(root, &["commit", "-q", "-m", "link"]);
        let profile = scan_repo_profile(&CliGit, &source(root)).unwrap();
        assert!(profile
            .instruction_files
            .iter()
            .all(|f| f.path != "AGENTS.md"));
    }

    #[test]
    fn an_unchanged_rescan_writes_nothing_and_a_changed_file_rewrites() {
        let dir = fixture();
        let root = dir.path();
        let store_dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(store_dir.path());
        assert!(scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap());
        assert!(!scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap());
        write(root, "CLAUDE.md", "new rules");
        git(root, &["commit", "-q", "-am", "rules"]);
        assert!(scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap());
        let held = er_store::kinds::repo_profile::load_repo_profile("acme", "widgets", &store)
            .expect("stored");
        let claude = held
            .instruction_files
            .iter()
            .find(|f| f.path == "CLAUDE.md")
            .unwrap();
        assert_eq!(claude.hash, content_hash(b"new rules"));
    }

    #[test]
    fn setup_is_never_set_up_then_current_then_stale_as_instruction_files_move() {
        let dir = fixture();
        let root = dir.path();
        let store_dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(store_dir.path());
        let verdict = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap();
        assert_eq!(verdict, SetupStaleness::NeverSetUp);
        scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap();
        let verdict = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap();
        assert_eq!(verdict, SetupStaleness::Current);
        write(root, "CLAUDE.md", "edited in the working tree only");
        let verdict = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap();
        assert_eq!(verdict, SetupStaleness::Current);
        git(root, &["commit", "-q", "-am", "rules"]);
        write(root, "AGENTS.md", "new");
        git(root, &["add", "AGENTS.md"]);
        git(root, &["rm", "-q", "docs/adr/0001-why.md"]);
        git(root, &["commit", "-q", "-m", "more"]);
        let verdict = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap();
        let SetupStaleness::Stale(stale) = verdict else {
            panic!("expected stale, got {verdict:?}");
        };
        assert_eq!(stale.added, ["AGENTS.md"]);
        assert_eq!(stale.removed, ["docs/adr/0001-why.md"]);
        assert_eq!(stale.changed, ["CLAUDE.md"]);
        scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap();
        let verdict = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap();
        assert_eq!(verdict, SetupStaleness::Current);
    }

    fn stored_file(store_dir: &Path) -> std::path::PathBuf {
        fn find(dir: &Path) -> Option<std::path::PathBuf> {
            for entry in std::fs::read_dir(dir).ok()? {
                let path = entry.ok()?.path();
                if path.is_dir() {
                    if let Some(found) = find(&path) {
                        return Some(found);
                    }
                } else if path.file_name().is_some_and(|n| n == "repo-profile.json") {
                    return Some(path);
                }
            }
            None
        }
        find(store_dir).expect("stored profile")
    }

    fn edit_stored(store_dir: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
        let path = stored_file(store_dir);
        let mut raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        edit(&mut raw);
        std::fs::write(path, serde_json::to_vec(&raw).unwrap()).unwrap();
    }

    #[test]
    fn a_profile_that_cannot_be_finished_against_is_an_error_not_a_first_run() {
        let dir = fixture();
        let root = dir.path();
        let store_dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(store_dir.path());
        scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap();
        edit_stored(store_dir.path(), |raw| raw["version"] = 99.into());
        let error = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap_err();
        assert!(error.to_string().contains("cannot be read"), "{error}");
        edit_stored(store_dir.path(), |raw| {
            raw["version"] = 1.into();
            raw["payload"]["repo"] = "other/widgets".into();
        });
        let error = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap_err();
        assert!(error.to_string().contains("other/widgets"), "{error}");
    }

    #[test]
    fn a_malformed_profile_reads_as_never_set_up_because_a_run_overwrites_it() {
        let dir = fixture();
        let root = dir.path();
        let store_dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(store_dir.path());
        scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap();
        std::fs::write(stored_file(store_dir.path()), b"{not json").unwrap();
        let verdict = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap();
        assert_eq!(verdict, SetupStaleness::NeverSetUp);
        assert!(scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap());
    }

    #[test]
    fn a_manifest_change_does_not_make_setup_stale() {
        let dir = fixture();
        let root = dir.path();
        let store_dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(store_dir.path());
        scan_and_store_repo_profile(&CliGit, &store, &source(root)).unwrap();
        write(root, "Cargo.toml", "[workspace]\n");
        git(root, &["commit", "-q", "-am", "manifest"]);
        let verdict = repo_setup_staleness(&CliGit, &store, &source(root)).unwrap();
        assert_eq!(verdict, SetupStaleness::Current);
    }

    fn fake_tree(paths: &[&str]) -> er_git::FakeGit {
        er_git::FakeGit::default().with_regular_files_at(Ok(paths
            .iter()
            .map(|path| er_git::TreeFile {
                path: (*path).to_string(),
                size: 10,
            })
            .collect()))
    }

    #[test]
    fn an_unreadable_instruction_file_fails_the_scan() {
        let git = fake_tree(&["CLAUDE.md"]).with_read_blob(Err(er_git::GitError::Failed {
            context: "timed out".into(),
            stderr: String::new(),
        }));
        let error = scan_repo_profile(&git, &source(Path::new("/repo"))).unwrap_err();
        assert!(error.to_string().contains("CLAUDE.md"), "{error}");
    }

    #[test]
    fn an_unreadable_manifest_fails_the_scan_and_a_non_utf8_one_is_skipped() {
        let failing = fake_tree(&["Cargo.toml"]).with_read_blob(Err(er_git::GitError::Failed {
            context: "spawn".into(),
            stderr: String::new(),
        }));
        assert!(scan_repo_profile(&failing, &source(Path::new("/repo"))).is_err());
        let binary = fake_tree(&["package.json"]).with_read_blob(Ok(vec![0xff, 0xfe]));
        let profile = scan_repo_profile(&binary, &source(Path::new("/repo"))).unwrap();
        assert!(profile.build_commands.is_empty());
        assert!(profile.languages.is_empty());
    }

    #[test]
    fn an_unknown_rev_fails_the_scan() {
        let dir = fixture();
        let mut bad = source(dir.path());
        bad.rev = "no-such-branch";
        assert!(scan_repo_profile(&CliGit, &bad).is_err());
        bad.rev = "--output=x";
        assert!(scan_repo_profile(&CliGit, &bad).is_err());
    }
}

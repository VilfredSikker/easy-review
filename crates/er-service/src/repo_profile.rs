use er_core::repo_profile::{
    assemble, content_hash, plan_scan, InstructionFile, RepoProfile, MAX_FILE_BYTES,
    TREE_LISTING_MAX_BYTES,
};
use er_core::slug::repo_name;
use er_git::Git;
use er_store::kinds::repo_profile::store_repo_profile;
use er_store::ArtifactStore;
use std::collections::BTreeMap;

pub struct ProfileSource<'a> {
    pub repo_root: &'a str,
    pub rev: &'a str,
    pub owner: &'a str,
    pub repo: &'a str,
}

pub fn scan_repo_profile(git: &dyn Git, source: &ProfileSource<'_>) -> anyhow::Result<RepoProfile> {
    let files = git.regular_files_at(source.repo_root, source.rev, TREE_LISTING_MAX_BYTES)?;
    let plan = plan_scan(files.iter().map(|file| (file.path.as_str(), file.size)));
    let read = |path: &str| {
        git.read_blob(
            source.repo_root,
            &format!("{}:{path}", source.rev),
            usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX),
        )
        .ok()
    };
    let texts: BTreeMap<String, String> = plan
        .manifests
        .iter()
        .filter_map(|(path, _)| Some((path.clone(), String::from_utf8(read(path)?).ok()?)))
        .collect();
    let instruction_files = plan
        .instructions
        .iter()
        .filter_map(|(path, kind)| {
            Some(InstructionFile {
                path: path.clone(),
                kind: kind.clone(),
                hash: content_hash(&read(path)?),
                extra: serde_json::Map::new(),
            })
        })
        .collect();
    Ok(assemble(
        repo_name(source.owner, source.repo),
        &plan,
        &texts,
        instruction_files,
    ))
}

pub fn scan_and_store_repo_profile(
    git: &dyn Git,
    store: &ArtifactStore,
    source: &ProfileSource<'_>,
) -> anyhow::Result<bool> {
    let profile = scan_repo_profile(git, source)?;
    store_repo_profile(source.owner, source.repo, store, profile)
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
    fn an_unknown_rev_fails_the_scan() {
        let dir = fixture();
        let mut bad = source(dir.path());
        bad.rev = "no-such-branch";
        assert!(scan_repo_profile(&CliGit, &bad).is_err());
        bad.rev = "--output=x";
        assert!(scan_repo_profile(&CliGit, &bad).is_err());
    }
}

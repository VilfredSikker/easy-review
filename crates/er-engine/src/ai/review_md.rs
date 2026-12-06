pub use er_agent::prompts::REVIEW_MD_PROMPT;
pub use er_core::review_md::{
    candidate_paths, read_text, render_review_md, ReviewMdSource, MAX_FILE_BYTES, MAX_TOTAL_BYTES,
    REVIEW_MD_FILE,
};

pub fn collect(
    git: &dyn er_git::Git,
    github: &dyn er_github::GitHub,
    source: &ReviewMdSource,
    raw_diff: &str,
) -> Option<String> {
    let (base_ref, files): (&str, Vec<(String, String)>) = match source {
        ReviewMdSource::None => return None,
        ReviewMdSource::Git {
            repo_root,
            base_ref,
        } => {
            let changed: Vec<String> = crate::git::parse_diff_headers(raw_diff)
                .into_iter()
                .map(|h| h.path)
                .collect();
            let candidates = candidate_paths(&changed);
            let present = git
                .paths_present_at(repo_root, base_ref, &candidates)
                .ok()?;
            let files = candidates
                .into_iter()
                .filter(|c| present.contains(c))
                .filter_map(|path| {
                    let bytes = git
                        .read_blob(repo_root, &format!("{base_ref}:{path}"), MAX_FILE_BYTES)
                        .ok()?;
                    Some((path, read_text(bytes)?))
                })
                .collect();
            (base_ref, files)
        }
        ReviewMdSource::Gh {
            repo_slug,
            base_ref,
        } => {
            let bytes = github
                .file_at_ref(repo_slug, "REVIEW.md", base_ref, MAX_FILE_BYTES)
                .ok()?;
            let files = read_text(bytes)
                .map(|t| vec![("REVIEW.md".to_string(), t)])
                .unwrap_or_default();
            (base_ref, files)
        }
    };
    render_review_md(base_ref, &files)
}

/// Write `text` to `review-md.md`, or remove a file left by an earlier run
/// when there is none, so an agent never reads rules the base no longer has.
pub fn write_review_md(er_dir: &str, text: Option<&str>) -> Result<(), String> {
    let dir = std::path::Path::new(er_dir);
    match text {
        Some(t) => super::prepared_diff::atomic_write(dir, REVIEW_MD_FILE, t),
        None => match std::fs::remove_file(dir.join(REVIEW_MD_FILE)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Failed to remove {REVIEW_MD_FILE}: {e}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn git(root: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-b", "main"]);
        git(dir.path(), &["config", "user.email", "t@example.invalid"]);
        git(dir.path(), &["config", "user.name", "Tests"]);
        dir
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn commit_all(root: &Path) {
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "c"]);
    }

    fn diff_for(path: &str) -> String {
        format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,1 +1,2 @@\n a\n+b\n"
        )
    }

    fn src(root: &Path) -> ReviewMdSource {
        ReviewMdSource::Git {
            repo_root: root.to_string_lossy().into_owned(),
            base_ref: "main".into(),
        }
    }

    #[test]
    fn collect_reads_the_base_not_the_branch() {
        let dir = repo();
        write(dir.path(), "REVIEW.md", "base rules");
        write(dir.path(), "a.rs", "a\n");
        commit_all(dir.path());
        git(dir.path(), &["checkout", "-b", "feat"]);
        write(dir.path(), "REVIEW.md", "pr rules");
        commit_all(dir.path());
        write(dir.path(), "REVIEW.md", "working rules");
        let out = collect(
            &*crate::ports::Ports::cli().git,
            &*crate::ports::Ports::cli().github,
            &src(dir.path()),
            &diff_for("a.rs"),
        )
        .unwrap();
        assert!(out.contains("base rules"));
        assert!(!out.contains("pr rules"));
        assert!(!out.contains("working rules"));
    }

    #[test]
    fn review_md_collect_reads_blobs_through_the_handle() {
        let fake = std::sync::Arc::new(
            er_git::FakeGit::default()
                .with_paths_present_at(Ok(vec!["REVIEW.md".to_string()]))
                .with_read_blob(Ok(b"handle rules".to_vec())),
        );
        let ports = crate::ports::Ports::with_git(fake.clone());
        let dir = repo();

        let out = collect(
            &*ports.git,
            &*ports.github,
            &src(dir.path()),
            &diff_for("a.rs"),
        )
        .unwrap();

        assert!(out.contains("handle rules"), "{out}");
        let calls = fake.calls();
        assert!(
            calls.iter().any(|c| c.starts_with("paths_present_at(")),
            "{calls:?}"
        );
        assert!(
            calls.iter().any(|c| c.starts_with("read_blob(")),
            "{calls:?}"
        );
    }

    #[test]
    fn collect_includes_a_subfolder_file_only_for_changed_paths() {
        let dir = repo();
        write(dir.path(), "REVIEW.md", "root rules");
        write(dir.path(), "svc/REVIEW.md", "svc rules");
        write(dir.path(), "web/REVIEW.md", "web rules");
        commit_all(dir.path());
        let out = collect(
            &*crate::ports::Ports::cli().git,
            &*crate::ports::Ports::cli().github,
            &src(dir.path()),
            &diff_for("svc/x.rs"),
        )
        .unwrap();
        assert!(out.contains("svc rules"));
        assert!(!out.contains("web rules"));
    }

    #[test]
    fn collect_is_none_without_review_md() {
        let dir = repo();
        write(dir.path(), "a.rs", "a\n");
        commit_all(dir.path());
        assert_eq!(
            collect(
                &*crate::ports::Ports::cli().git,
                &*crate::ports::Ports::cli().github,
                &src(dir.path()),
                &diff_for("a.rs")
            ),
            None
        );
    }

    #[test]
    fn collect_is_none_for_an_unknown_base_ref() {
        let dir = repo();
        write(dir.path(), "REVIEW.md", "rules");
        commit_all(dir.path());
        let source = ReviewMdSource::Git {
            repo_root: dir.path().to_string_lossy().into_owned(),
            base_ref: "nope".into(),
        };
        assert_eq!(
            collect(
                &*crate::ports::Ports::cli().git,
                &*crate::ports::Ports::cli().github,
                &source,
                &diff_for("a.rs")
            ),
            None
        );
    }

    #[test]
    fn write_review_md_removes_a_stale_file() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        write_review_md(d, Some("x")).unwrap();
        assert!(dir.path().join(REVIEW_MD_FILE).exists());
        write_review_md(d, None).unwrap();
        assert!(!dir.path().join(REVIEW_MD_FILE).exists());
        write_review_md(d, None).unwrap();
    }

    #[test]
    fn collect_stops_at_the_total_cap() {
        let dir = repo();
        let big = "x".repeat(15 * 1024);
        for rel in [
            "REVIEW.md",
            "a/REVIEW.md",
            "a/b/REVIEW.md",
            "a/b/c/REVIEW.md",
        ] {
            write(dir.path(), rel, &big);
        }
        commit_all(dir.path());
        let out = collect(
            &*crate::ports::Ports::cli().git,
            &*crate::ports::Ports::cli().github,
            &src(dir.path()),
            &diff_for("a/b/c/d.rs"),
        )
        .unwrap();
        assert!(out.len() <= MAX_TOTAL_BYTES + 512);
        assert!(out.ends_with("more REVIEW.md files not included)"));
    }
}

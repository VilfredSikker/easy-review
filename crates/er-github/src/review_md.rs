use er_core::review_md::{
    candidate_paths, read_text, render_review_md, ReviewMdSource, MAX_FILE_BYTES,
};

pub fn collect(
    git: &dyn er_git::Git,
    github: &dyn crate::GitHub,
    source: &ReviewMdSource,
    raw_diff: &str,
) -> Option<String> {
    let (base_ref, files): (&str, Vec<(String, String)>) = match source {
        ReviewMdSource::None => return None,
        ReviewMdSource::Git {
            repo_root,
            base_ref,
        } => {
            let changed: Vec<String> = er_core::diff::parse_diff_headers(raw_diff)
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
            let changed: Vec<String> = er_core::diff::parse_diff_headers(raw_diff)
                .into_iter()
                .map(|h| h.path)
                .collect();
            let candidates = candidate_paths(&changed);
            let files = match github.files_at_ref(repo_slug, base_ref, &candidates, MAX_FILE_BYTES)
            {
                Ok(found) => found
                    .into_iter()
                    .filter_map(|(path, text)| Some((path, read_text(text.into_bytes())?)))
                    .collect(),
                Err(error) => {
                    log::debug!("REVIEW.md batch read failed, falling back to root: {error}");
                    github
                        .file_at_ref(repo_slug, "REVIEW.md", base_ref, MAX_FILE_BYTES)
                        .ok()
                        .and_then(read_text)
                        .map(|text| vec![("REVIEW.md".to_string(), text)])
                        .unwrap_or_default()
                }
            };
            (base_ref, files)
        }
    };
    render_review_md(base_ref, &files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FakeGitHub, GhError};
    use er_core::review_md::MAX_TOTAL_BYTES;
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

    fn gh_src() -> ReviewMdSource {
        ReviewMdSource::Gh {
            repo_slug: "acme/app".into(),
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

    #[test]
    fn collect_reads_remote_ancestors_from_one_batch() {
        let fake = std::sync::Arc::new(FakeGitHub::default().with_files_at_ref(Ok(vec![
            ("REVIEW.md".to_string(), "root rules".to_string()),
            ("svc/REVIEW.md".to_string(), "svc rules".to_string()),
        ])));
        let ports = crate::ports::Ports::with_github(fake.clone());
        let out = collect(
            &*ports.git,
            &*ports.github,
            &gh_src(),
            &diff_for("svc/x.rs"),
        )
        .unwrap();
        let root = out.find("root rules").unwrap();
        let svc = out.find("svc rules").unwrap();
        assert!(root < svc, "{out}");
        let calls = fake.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("files_at_ref("))
                .count(),
            1,
            "{calls:?}"
        );
        assert!(
            calls
                .iter()
                .any(|call| call.contains("paths=[\"REVIEW.md\", \"svc/REVIEW.md\"]")),
            "{calls:?}"
        );
        assert!(
            !calls.iter().any(|call| call.starts_with("file_at_ref(")),
            "{calls:?}"
        );
    }

    #[test]
    fn collect_falls_back_to_root_when_the_batch_fails() {
        let fake = std::sync::Arc::new(
            FakeGitHub::default()
                .with_files_at_ref(Err(GhError::NotFound {
                    message: "batch failed".into(),
                }))
                .with_file_at_ref(Ok(b"root rules".to_vec())),
        );
        let ports = crate::ports::Ports::with_github(fake.clone());
        let out = collect(
            &*ports.git,
            &*ports.github,
            &gh_src(),
            &diff_for("svc/x.rs"),
        )
        .unwrap();
        assert!(out.contains("root rules"), "{out}");
        assert_eq!(out.matches("## ").count(), 1, "{out}");
        assert!(!out.contains("svc/REVIEW.md"), "{out}");
        let calls = fake.calls();
        assert!(
            calls.iter().any(|call| call.starts_with("file_at_ref(")),
            "{calls:?}"
        );
    }

    #[test]
    fn collect_does_not_fall_back_when_the_batch_is_empty() {
        let fake = std::sync::Arc::new(
            FakeGitHub::default()
                .with_files_at_ref(Ok(Vec::new()))
                .with_file_at_ref(Ok(b"root rules".to_vec())),
        );
        let ports = crate::ports::Ports::with_github(fake.clone());
        assert_eq!(
            collect(
                &*ports.git,
                &*ports.github,
                &gh_src(),
                &diff_for("svc/x.rs")
            ),
            None
        );
        let calls = fake.calls();
        assert!(
            !calls.iter().any(|call| call.starts_with("file_at_ref(")),
            "{calls:?}"
        );
    }

    #[test]
    fn collect_is_none_when_the_batch_and_the_root_fail() {
        let fake = std::sync::Arc::new(
            FakeGitHub::default()
                .with_files_at_ref(Err(GhError::NotFound {
                    message: "batch failed".into(),
                }))
                .with_file_at_ref(Err(GhError::NotFound {
                    message: "root missing".into(),
                })),
        );
        let ports = crate::ports::Ports::with_github(fake);
        assert_eq!(
            collect(
                &*ports.git,
                &*ports.github,
                &gh_src(),
                &diff_for("svc/x.rs")
            ),
            None
        );
    }

    #[test]
    fn collect_batches_at_most_sixty_four_candidates() {
        let fake = std::sync::Arc::new(FakeGitHub::default().with_files_at_ref(Ok(Vec::new())));
        let ports = crate::ports::Ports::with_github(fake.clone());
        let raw: String = (0..100)
            .map(|index| diff_for(&format!("d{index:03}/x.rs")))
            .collect();
        assert_eq!(collect(&*ports.git, &*ports.github, &gh_src(), &raw), None);
        let calls = fake.calls();
        let batch: Vec<&String> = calls
            .iter()
            .filter(|call| call.starts_with("files_at_ref("))
            .collect();
        assert_eq!(batch.len(), 1, "{calls:?}");
        assert_eq!(batch[0].matches("REVIEW.md").count(), 64, "{}", batch[0]);
        assert!(
            batch[0].contains("paths=[\"REVIEW.md\", \"d000/REVIEW.md\""),
            "{}",
            batch[0]
        );
    }
}

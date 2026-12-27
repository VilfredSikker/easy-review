use anyhow::Result;
use er_git::{Git, GitError};

use crate::repo::parse_origin_remote;
use crate::{default_handle, with_gh_sentence, CliGitHub, GhError, GitHub};

const REMOTE_PR_MAX_CHANGED_FILES: u64 = 10_000;
const REMOTE_PR_MAX_LINE_CHANGES: u64 = 5_000_000;

impl CliGitHub {
    pub(crate) fn pr_size_check_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<(), GhError> {
        let repo_slug = format!("{owner}/{repo}");
        let n = number.to_string();
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &n,
                "--repo",
                &repo_slug,
                "--json",
                "additions,deletions,changedFiles",
                "--jq",
                r#"{additions: .additions, deletions: .deletions, files: .changedFiles}"#,
            ],
            None,
        )?;
        let v: serde_json::Value =
            serde_json::from_slice(&out.body).map_err(|error| GhError::Local {
                message: format!("PR size JSON: {error}"),
            })?;
        let additions = v["additions"].as_u64().unwrap_or(0);
        let deletions = v["deletions"].as_u64().unwrap_or(0);
        let files = v["files"].as_u64().unwrap_or(0);
        let lines = additions.saturating_add(deletions);

        if files > REMOTE_PR_MAX_CHANGED_FILES || lines > REMOTE_PR_MAX_LINE_CHANGES {
            return Err(GhError::Local {
                message: format!(
                    "PR #{number} is too large to review here ({files} files, +{additions}/-{deletions} lines). \
                     Open a smaller PR, or clone {owner}/{repo} locally."
                ),
            });
        }
        Ok(())
    }
}

impl CliGitHub {
    pub(crate) fn pr_file_changes_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Vec<crate::PrFileChange>, GhError> {
        let repo_slug = format!("{owner}/{repo}");
        let n = number.to_string();
        let out = self.run_gh_args(
            &["pr", "view", &n, "--repo", &repo_slug, "--json", "files"],
            None,
        )?;
        parse_pr_file_changes(&out.body)
    }
}

fn parse_pr_file_changes(body: &[u8]) -> Result<Vec<crate::PrFileChange>, GhError> {
    #[derive(serde::Deserialize)]
    struct Files {
        #[serde(default)]
        files: Vec<crate::PrFileChange>,
    }
    serde_json::from_slice::<Files>(body)
        .map(|parsed| parsed.files)
        .map_err(|error| GhError::Local {
            message: format!("PR files JSON: {error}"),
        })
}

fn diff_is_too_large(error: &GhError) -> bool {
    matches!(error, GhError::TooLarge { .. })
}

pub fn gh_pr_size_check_remote(owner: &str, repo: &str, number: u64) -> Result<()> {
    default_handle()
        .pr_size_check_remote(owner, repo, number)
        .map_err(|error| with_gh_sentence(format!("Failed to check PR #{number} size"), error))
}

impl CliGitHub {
    pub(crate) fn pr_diff_remote(
        &self,
        git: &dyn Git,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<String, GhError> {
        self.pr_size_check_remote(owner, repo, number)?;
        let repo_slug = format!("{owner}/{repo}");
        let n = number.to_string();
        match self.run_gh_args(&["pr", "diff", &n, "--repo", &repo_slug], None) {
            Ok(out) => Ok(String::from_utf8_lossy(&out.body).to_string()),
            Err(error) if diff_is_too_large(&error) => {
                self.pr_diff_via_clone(git, owner, repo, number)
            }
            Err(error) => Err(error),
        }
    }
}

pub fn gh_pr_diff_remote(git: &dyn Git, owner: &str, repo: &str, number: u64) -> Result<String> {
    default_handle()
        .pr_diff_remote(git, owner, repo, number)
        .map_err(|error| with_gh_sentence("Failed to get PR diff", error))
}

impl CliGitHub {
    pub(crate) fn pr_diff(
        &self,
        git: &dyn Git,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<String, GhError> {
        let n = pr_number.to_string();
        match self.run_gh_args(&["pr", "diff", &n], Some(repo_root)) {
            Ok(out) => Ok(String::from_utf8_lossy(&out.body).to_string()),
            Err(error) if diff_is_too_large(&error) => {
                self.pr_diff_too_large_fallback(git, pr_number, repo_root)
            }
            Err(error) => Err(error),
        }
    }
}

pub fn gh_pr_diff(git: &dyn Git, pr_number: u64, repo_root: &str) -> Result<String> {
    default_handle()
        .pr_diff(git, pr_number, repo_root)
        .map_err(|error| with_gh_sentence("Failed to get PR diff", error))
}

impl CliGitHub {
    fn pr_diff_too_large_fallback(
        &self,
        git: &dyn Git,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<String, GhError> {
        let local = self.pr_diff_via_local_git(git, pr_number, repo_root);
        let Err(local_err) = local else {
            return local;
        };
        let Some((owner, repo)) = parse_origin_remote(git, repo_root) else {
            return Err(GhError::Local {
                message: format!("{local_err}: GitHub refused to render this large PR diff"),
            });
        };
        match self.pr_diff_via_clone(git, &owner, &repo, pr_number) {
            Ok(diff) => Ok(diff),
            Err(clone_err) => Err(GhError::Local {
                message: format!(
                    "GitHub refused to render this large PR diff; local git diff also failed: {local_err:#}: {clone_err}"
                ),
            }),
        }
    }

    fn pr_diff_via_local_git(
        &self,
        git: &dyn Git,
        pr_number: u64,
        repo_root: &str,
    ) -> Result<String, GhError> {
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &pr_number.to_string(),
                "--json",
                "baseRefOid,headRefOid",
                "--jq",
                r#"[.baseRefOid, .headRefOid] | @tsv"#,
            ],
            Some(repo_root),
        )?;
        let text = String::from_utf8_lossy(&out.body).trim().to_string();
        let (base_sha, head_sha) = text
            .split_once('\t')
            .filter(|(base, head)| !base.is_empty() && !head.is_empty())
            .ok_or_else(|| anyhow::anyhow!("Unexpected gh pr view output: {text}"))?;

        match git.fetch(repo_root, &["--no-tags", "origin", base_sha, head_sha]) {
            Ok(()) => {}
            Err(GitError::Failed { stderr, .. }) => {
                return Err(GhError::Local {
                    message: format!("Failed to fetch PR commits: {}", stderr.trim()),
                });
            }
            Err(e) => {
                return Err(GhError::from(
                    anyhow::Error::from(e).context("Failed to fetch PR commits"),
                ));
            }
        }
        git_merge_base_diff(git, repo_root, base_sha, head_sha).map_err(GhError::from)
    }
}

pub(crate) fn git_merge_base_diff(
    git: &dyn Git,
    repo_root: &str,
    base: &str,
    head: &str,
) -> Result<String> {
    let range = format!("{base}...{head}");
    match git.diff_revs(repo_root, &[&range]) {
        Ok(diff) => Ok(diff),
        Err(GitError::Failed { stderr, .. }) => {
            anyhow::bail!("git diff failed for large PR: {}", stderr.trim());
        }
        Err(e) => Err(anyhow::Error::from(e).context("Failed to run git diff for large PR")),
    }
}

impl CliGitHub {
    pub(crate) fn commit_shas_remote(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<(String, String), GhError> {
        let repo_slug = format!("{owner}/{repo}");
        let n = number.to_string();
        let out = self.run_gh_args(
            &[
                "pr",
                "view",
                &n,
                "--repo",
                &repo_slug,
                "--json",
                "baseRefOid,headRefOid",
                "--jq",
                r#"[.baseRefOid, .headRefOid] | @tsv"#,
            ],
            None,
        )?;
        let text = String::from_utf8_lossy(&out.body).trim().to_string();
        let (base_sha, head_sha) = text
            .split_once('\t')
            .ok_or_else(|| anyhow::anyhow!("Unexpected gh pr view output: {text}"))?;
        if base_sha.is_empty() || head_sha.is_empty() {
            return Err(GhError::Local {
                message: format!("Missing base or head SHA for PR #{number}"),
            });
        }
        Ok((base_sha.to_string(), head_sha.to_string()))
    }
}

pub fn gh_pr_commit_shas_remote(owner: &str, repo: &str, number: u64) -> Result<(String, String)> {
    default_handle()
        .commit_shas_remote(owner, repo, number)
        .map_err(|error| with_gh_sentence(format!("Failed to get PR #{number} commit SHAs"), error))
}

impl CliGitHub {
    fn merge_base_remote(
        &self,
        owner: &str,
        repo: &str,
        base_sha: &str,
        head_sha: &str,
    ) -> Result<String, GhError> {
        let path =
            format!("repos/{owner}/{repo}/compare/{base_sha}...{head_sha}?per_page=1&page=2");
        let out = self.run_gh_args(&["api", &path, "--jq", ".merge_base_commit.sha"], None)?;
        let sha = String::from_utf8_lossy(&out.body).trim().to_string();
        if !er_core::preview_key::valid_oid(&sha) {
            return Err(GhError::Local {
                message: format!("GitHub named no merge base for {base_sha}...{head_sha}"),
            });
        }
        Ok(sha)
    }

    fn pr_diff_via_clone(
        &self,
        git: &dyn Git,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<String, GhError> {
        let (base_sha, head_sha) = self.commit_shas_remote(owner, repo, number)?;
        let merge_base = self.merge_base_remote(owner, repo, &base_sha, &head_sha)?;
        let repo_url = format!("https://github.com/{owner}/{repo}.git");
        let tmp_dir = tempfile::Builder::new()
            .prefix("er-remote-")
            .tempdir()
            .map_err(|error| GhError::Local {
                message: format!("Failed to create temp dir for large PR diff: {error}"),
            })?;
        let tmp_path = tmp_dir
            .path()
            .to_str()
            .ok_or_else(|| GhError::Local {
                message: "Temp dir path is not valid UTF-8".to_string(),
            })?
            .to_string();

        match git.shallow_clone(&repo_url, &tmp_path) {
            Ok(()) => {}
            Err(GitError::Failed { stderr, .. }) => {
                return Err(GhError::Local {
                    message: format!("Shallow clone failed: {}", stderr.trim()),
                });
            }
            Err(e) => {
                return Err(GhError::from(
                    anyhow::Error::from(e).context("Failed to shallow clone for large PR diff"),
                ));
            }
        }

        match git.fetch(&tmp_path, &["--depth=1", "origin", &merge_base, &head_sha]) {
            Ok(()) => {}
            Err(GitError::Failed { stderr, .. }) => {
                return Err(GhError::Local {
                    message: format!("Failed to fetch PR commits: {}", stderr.trim()),
                });
            }
            Err(e) => {
                return Err(GhError::from(
                    anyhow::Error::from(e).context("Failed to fetch PR commits"),
                ));
            }
        }

        let diff = match git.diff_revs(&tmp_path, &[&merge_base, &head_sha]) {
            Ok(diff) => diff,
            Err(e) => {
                drop(tmp_dir);
                return Err(match e {
                    GitError::Failed { stderr, .. } => GhError::Local {
                        message: format!("git diff failed in cloned repo: {}", stderr.trim()),
                    },
                    other => GhError::from(
                        anyhow::Error::from(other)
                            .context("Failed to generate diff from cloned repo"),
                    ),
                });
            }
        };

        drop(tmp_dir);

        Ok(diff)
    }
}

impl CliGitHub {
    pub(crate) fn api_get_bounded(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, GhError> {
        let args = vec![
            "api".to_string(),
            path.to_string(),
            "-H".to_string(),
            "Accept: application/vnd.github.raw+json".to_string(),
        ];
        let output = self.run_gh(&args, None, Some(max_bytes))?;
        Ok(output.body)
    }

    pub(crate) fn file_at_ref(
        &self,
        repo_slug: &str,
        path: &str,
        git_ref: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, GhError> {
        fn encode(s: &str) -> String {
            s.bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.') {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect()
        }
        self.api_get_bounded(
            &format!(
                "repos/{repo_slug}/contents/{}?ref={}",
                encode(path),
                encode(git_ref)
            ),
            max_bytes,
        )
    }

    pub(crate) fn files_at_ref(
        &self,
        repo_slug: &str,
        git_ref: &str,
        paths: &[String],
        max_bytes_each: usize,
    ) -> Result<Vec<(String, String)>, GhError> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let (owner, name) = match repo_slug.split_once('/') {
            Some((owner, name)) if !owner.is_empty() && !name.is_empty() && !name.contains('/') => {
                (owner, name)
            }
            _ => {
                return Err(GhError::NotFound {
                    message: format!("invalid repository slug: {repo_slug}"),
                })
            }
        };
        if git_ref.is_empty() {
            return Err(GhError::NotFound {
                message: "empty git ref".to_string(),
            });
        }
        let args = blob_batch_args(owner, name, git_ref, paths);
        let output = self.run_gh(&args, None, Some(2 * 1024 * 1024))?;
        let json = String::from_utf8_lossy(&output.body);
        parse_blob_batch(&json, paths, max_bytes_each)
    }
}

fn blob_batch_query(path_count: usize) -> String {
    let mut variables = vec!["$owner:String!".to_string(), "$name:String!".to_string()];
    let mut fields = Vec::with_capacity(path_count);
    for index in 0..path_count {
        variables.push(format!("$e{index}:String!"));
        fields.push(format!(
            "f{index}: object(expression: $e{index}){{... on Blob{{text isBinary isTruncated byteSize}}}}"
        ));
    }
    format!(
        "query({}){{repository(owner:$owner,name:$name){{{}}} {}}}",
        variables.join(","),
        fields.join(" "),
        crate::lookup::RATE_LIMIT_FIELDS
    )
}

fn blob_batch_args(owner: &str, name: &str, git_ref: &str, paths: &[String]) -> Vec<String> {
    let query = blob_batch_query(paths.len());
    let keys: Vec<String> = (0..paths.len()).map(|index| format!("e{index}")).collect();
    let expressions: Vec<String> = paths
        .iter()
        .map(|path| format!("{git_ref}:{path}"))
        .collect();
    let mut strings: Vec<(&str, &str)> = vec![("owner", owner), ("name", name)];
    for (key, expression) in keys.iter().zip(expressions.iter()) {
        strings.push((key.as_str(), expression.as_str()));
    }
    crate::cli::graphql_args(&query, &strings, &[])
}

fn parse_blob_batch(
    json: &str,
    paths: &[String],
    max_bytes_each: usize,
) -> Result<Vec<(String, String)>, GhError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|error| GhError::NotFound {
            message: format!("REVIEW.md batch JSON: {error}"),
        })?;
    let repository = value
        .get("data")
        .and_then(|data| data.get("repository"))
        .filter(|repository| !repository.is_null())
        .ok_or_else(|| GhError::NotFound {
            message: "REVIEW.md batch returned no repository".to_string(),
        })?;
    let mut files = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let Some(node) = repository.get(format!("f{index}")) else {
            continue;
        };
        let Some(text) = node.get("text").and_then(|value| value.as_str()) else {
            continue;
        };
        if node.get("isBinary").and_then(|value| value.as_bool()) == Some(true) {
            continue;
        }
        if node.get("isTruncated").and_then(|value| value.as_bool()) == Some(true) {
            continue;
        }
        let Some(byte_size) = node.get("byteSize").and_then(|value| value.as_u64()) else {
            continue;
        };
        if byte_size > max_bytes_each as u64 {
            continue;
        }
        files.push((path.clone(), text.to_string()));
    }
    Ok(files)
}

pub fn gh_file_at_ref(
    repo_slug: &str,
    path: &str,
    git_ref: &str,
    max_bytes: usize,
) -> Result<Vec<u8>> {
    default_handle()
        .file_at_ref(repo_slug, path, git_ref, max_bytes)
        .map_err(anyhow::Error::from)
}

pub fn gh_pr_prod_diff_stats(
    git: &dyn Git,
    github: &dyn GitHub,
    owner: &str,
    repo: &str,
    number: u64,
) -> Result<er_core::diff::ProdDiffStats> {
    let raw = github
        .pr_diff_remote(git, owner, repo, number)
        .map_err(|error| with_gh_sentence("Failed to get PR diff", error))?;
    Ok(er_core::diff::ProdDiffStats::from_raw_diff(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::ScriptedRunner;
    use std::sync::Arc;

    fn too_large_pr(answers: &[(&[&str], &str)]) -> (Arc<ScriptedRunner>, CliGitHub) {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "pr", "view"],
            Ok(ScriptedRunner::output(
                0,
                r#"{"additions":1,"deletions":0,"files":1}"#,
                "",
            )),
        );
        runner.script(
            &["gh", "pr", "diff"],
            Ok(ScriptedRunner::output(
                1,
                "",
                "gh: HTTP 406: the diff exceeded the maximum number of files",
            )),
        );
        for (prefix, stdout) in answers {
            runner.script(prefix, Ok(ScriptedRunner::output(0, *stdout, "")));
        }
        let github = CliGitHub::new(runner.clone());
        (runner, github)
    }

    #[test]
    fn file_changes_come_from_one_pr_view_and_carry_each_files_counts() {
        let runner = Arc::new(ScriptedRunner::new());
        runner.script(
            &["gh", "pr", "view"],
            Ok(ScriptedRunner::output(
                0,
                r#"{"files":[{"path":"src/lib.rs","additions":12,"deletions":3},{"path":"tests/it.rs","additions":40,"deletions":0}]}"#,
                "",
            )),
        );
        let github = CliGitHub::new(runner.clone());

        let files = github.pr_file_changes_remote("o", "r", 7).unwrap();

        assert_eq!(
            files,
            [
                crate::PrFileChange {
                    path: "src/lib.rs".into(),
                    additions: 12,
                    deletions: 3,
                },
                crate::PrFileChange {
                    path: "tests/it.rs".into(),
                    additions: 40,
                    deletions: 0,
                },
            ]
        );
        let calls = runner.calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(
            calls[0],
            ["gh", "pr", "view", "7", "--repo", "o/r", "--json", "files"]
        );
    }

    #[test]
    fn a_malformed_files_answer_is_an_error() {
        assert!(parse_pr_file_changes(b"not json").is_err());
        assert_eq!(parse_pr_file_changes(b"{}").unwrap(), []);
    }

    #[test]
    fn the_clone_fallback_diffs_the_merge_base_against_the_head() {
        let (runner, github) = too_large_pr(&[
            (&["gh", "pr", "view"], "ba5e\tbead"),
            (&["gh", "api"], "f0f0\n"),
        ]);
        let git = er_git::FakeGit::default()
            .with_shallow_clone(Ok(()))
            .with_fetch(Ok(()))
            .with_diff_revs(Ok("the diff".into()));

        assert_eq!(
            github.pr_diff_remote(&git, "o", "r", 7).unwrap(),
            "the diff"
        );

        let calls = git.calls();
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("diff_revs(") && c.contains(r#"["f0f0", "bead"]"#)),
            "{calls:?}"
        );
        assert!(!calls.iter().any(|c| c.contains("ba5e")), "{calls:?}");
        assert!(
            runner
                .calls()
                .iter()
                .flatten()
                .any(|arg| arg.starts_with("repos/o/r/compare/ba5e...bead")),
            "{:?}",
            runner.calls()
        );
    }

    #[test]
    fn the_clone_fallback_refuses_a_merge_base_that_is_not_a_commit() {
        for answer in ["", "null", "--output=x"] {
            let (_runner, github) = too_large_pr(&[
                (&["gh", "pr", "view"], "ba5e\tbead"),
                (&["gh", "api"], answer),
            ]);
            let git = er_git::FakeGit::default()
                .with_shallow_clone(Ok(()))
                .with_fetch(Ok(()))
                .with_diff_revs(Ok("the diff".into()));
            assert!(
                github.pr_diff_remote(&git, "o", "r", 7).is_err(),
                "{answer:?}"
            );
            assert!(git.calls().is_empty(), "{:?}", git.calls());
        }
    }

    #[test]
    fn blob_batch_args_send_every_path_as_a_variable() {
        let paths = vec!["REVIEW.md".to_string(), "svc/REVIEW.md".to_string()];
        let args = blob_batch_args("acme", "app", "main", &paths);
        let query = args
            .iter()
            .find_map(|arg| arg.strip_prefix("query="))
            .expect("query argument");
        assert!(query.contains("f1: object(expression: $e1)"), "{query}");
        assert!(query.contains(crate::lookup::RATE_LIMIT_FIELDS), "{query}");
        assert!(!query.contains("REVIEW.md"), "{query}");
        assert!(
            args.iter().any(|arg| arg == "e0=main:REVIEW.md"),
            "{args:?}"
        );
        assert!(
            args.iter().any(|arg| arg == "e1=main:svc/REVIEW.md"),
            "{args:?}"
        );
    }

    #[test]
    fn parse_blob_batch_keeps_text_files_in_order() {
        let paths: Vec<String> = ["root", "null", "binary", "truncated", "big", "empty", "sub"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        let json = r#"{"data":{"repository":{
            "f0":{"text":"root rules","isBinary":false,"isTruncated":false,"byteSize":10},
            "f1":null,
            "f2":{"text":"binary","isBinary":true,"isTruncated":false,"byteSize":6},
            "f3":{"text":"truncated","isBinary":false,"isTruncated":true,"byteSize":9},
            "f4":{"text":"big","isBinary":false,"isTruncated":false,"byteSize":101},
            "f5":{},
            "f6":{"text":"sub rules","isBinary":false,"isTruncated":false,"byteSize":9}
        }}}"#;
        let files = parse_blob_batch(json, &paths, 100).unwrap();
        assert_eq!(
            files,
            vec![
                ("root".to_string(), "root rules".to_string()),
                ("sub".to_string(), "sub rules".to_string()),
            ]
        );
    }

    #[test]
    fn parse_blob_batch_without_repository_is_an_error() {
        let paths = vec!["REVIEW.md".to_string()];
        assert!(parse_blob_batch(r#"{"data":{"repository":null}}"#, &paths, 100).is_err());
        assert!(parse_blob_batch(r#"{"data":{}}"#, &paths, 100).is_err());
        assert!(parse_blob_batch("not json", &paths, 100).is_err());
    }

    #[test]
    fn files_at_ref_rejects_a_bad_slug_and_empty_paths() {
        let runner = Arc::new(ScriptedRunner::new());
        let github = CliGitHub::new(runner.clone());
        let paths = vec!["REVIEW.md".to_string()];
        assert!(github.files_at_ref("noslash", "main", &paths, 100).is_err());
        assert!(github.files_at_ref("a/b/c", "main", &paths, 100).is_err());
        assert!(github.files_at_ref("acme/app", "", &paths, 100).is_err());
        assert_eq!(
            github.files_at_ref("acme/app", "main", &[], 100).unwrap(),
            Vec::new()
        );
        assert!(runner.calls().is_empty(), "{:?}", runner.calls());
    }
}

use crate::error::{invalid, spawn_error, GitError};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    pub path: String,
    pub size: u64,
}

pub(crate) fn git_regular_files_at(
    root: &str,
    rev: &str,
    max_bytes: usize,
) -> Result<Vec<TreeFile>, GitError> {
    if rev.is_empty() || rev.starts_with('-') {
        return Err(invalid(format!("Invalid revision: {rev}")));
    }
    let output = crate::proc::run_with_bounded_stdout(
        Command::new("git").current_dir(root).args([
            "ls-tree",
            "-r",
            "-l",
            "-z",
            "--full-tree",
            rev,
            "--",
        ]),
        std::time::Duration::from_secs(20),
        max_bytes,
    )
    .map_err(|e| spawn_error("Revision could not be listed", e))?;
    if !output.status.success() {
        return Err(GitError::Failed {
            context: "Revision could not be listed".into(),
            stderr: String::new(),
        });
    }
    Ok(parse_long_tree(&output.stdout))
}

fn parse_long_tree(bytes: &[u8]) -> Vec<TreeFile> {
    bytes
        .split(|byte| *byte == 0)
        .filter_map(|record| {
            let record = std::str::from_utf8(record).ok()?;
            let (meta, path) = record.split_once('\t')?;
            let mut fields = meta.split_whitespace();
            let mode = fields.next()?;
            let kind = fields.next()?;
            let _oid = fields.next()?;
            let size = fields.next()?.parse().ok()?;
            (kind == "blob" && matches!(mode, "100644" | "100755")).then(|| TreeFile {
                path: path.to_string(),
                size,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_regular_blobs_are_listed() {
        let mut text = concat!(
            "100644 blob aaaa      12\tREADME.md\0",
            "100755 blob bbbb       3\tscripts/run.sh\0",
            "120000 blob cccc       9\tlink\0",
            "160000 commit dddd       -\tvendor/sub\0",
        )
        .as_bytes()
        .to_vec();
        text.extend_from_slice(b"100644 blob eeee       1\tbad-\xff.md\0");
        assert_eq!(
            parse_long_tree(&text),
            vec![
                TreeFile {
                    path: "README.md".into(),
                    size: 12
                },
                TreeFile {
                    path: "scripts/run.sh".into(),
                    size: 3
                },
            ]
        );
    }
}

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Context;

pub const SOURCE: &str = "crates/er-engine/src";
pub const LIST_FILE: &str = "er-engine-files.txt";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Drain {
    pub unlisted: Vec<String>,
    pub stale: Vec<String>,
    pub pruned: BTreeSet<String>,
}

impl Drain {
    pub fn passes(&self) -> bool {
        self.unlisted.is_empty() && self.stale.is_empty()
    }
}

pub fn parse(list: &str) -> BTreeSet<String> {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn render(list: &BTreeSet<String>) -> String {
    list.iter().fold(String::new(), |mut out, path| {
        out.push_str(path);
        out.push('\n');
        out
    })
}

pub fn evaluate(listed: &BTreeSet<String>, present: &BTreeSet<String>) -> Drain {
    Drain {
        unlisted: present.difference(listed).cloned().collect(),
        stale: listed.difference(present).cloned().collect(),
        pruned: listed.intersection(present).cloned().collect(),
    }
}

pub fn present(root: &Path) -> anyhow::Result<BTreeSet<String>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeSet<String>) -> anyhow::Result<()> {
        for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file() && path.extension().is_some_and(|e| e == "rs") {
                let rel = path.strip_prefix(root)?;
                out.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut out = BTreeSet::new();
    walk(root, &root.join(SOURCE), &mut out)?;
    Ok(out)
}

pub fn listed(root: &Path) -> anyhow::Result<BTreeSet<String>> {
    let path = root.join(LIST_FILE);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    Ok(parse(&text))
}

pub fn check(root: &Path) -> anyhow::Result<Drain> {
    Ok(evaluate(&listed(root)?, &present(root)?))
}

pub fn prune(root: &Path) -> anyhow::Result<Drain> {
    let drain = check(root)?;
    let path = root.join(LIST_FILE);
    std::fs::write(&path, render(&drain.pruned))
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(drain)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEPT: &str = "crates/er-engine/src/lib.rs";
    const AI: &str = "crates/er-engine/src/ai/mod.rs";

    fn tree(files: &[&str], list: &[&str]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for file in files {
            let path = tmp.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let list: BTreeSet<String> = list.iter().map(ToString::to_string).collect();
        std::fs::write(tmp.path().join(LIST_FILE), render(&list)).unwrap();
        tmp
    }

    #[test]
    fn a_listed_tree_passes() {
        let tmp = tree(&[KEPT, AI], &[KEPT, AI]);
        let drain = check(tmp.path()).unwrap();
        assert!(drain.passes(), "{drain:?}");
    }

    #[test]
    fn a_new_file_under_ai_fails() {
        let planted = "crates/er-engine/src/ai/planted.rs";
        let tmp = tree(&[KEPT, AI, planted], &[KEPT, AI]);
        let drain = check(tmp.path()).unwrap();
        assert!(!drain.passes());
        assert_eq!(drain.unlisted, [planted]);
        assert!(drain.stale.is_empty());
    }

    #[test]
    fn a_listed_file_that_is_gone_fails_as_stale() {
        let tmp = tree(&[KEPT], &[KEPT, AI]);
        let drain = check(tmp.path()).unwrap();
        assert!(!drain.passes());
        assert_eq!(drain.stale, [AI]);
        assert!(drain.unlisted.is_empty());
    }

    #[test]
    fn a_file_outside_the_engine_or_not_rust_is_not_counted() {
        let tmp = tree(
            &[
                KEPT,
                "crates/er-core/src/new.rs",
                "crates/er-engine/src/ai/CLAUDE.md",
            ],
            &[KEPT],
        );
        let drain = check(tmp.path()).unwrap();
        assert!(drain.passes(), "{drain:?}");
    }

    #[test]
    fn prune_removes_gone_files_and_never_adds() {
        let planted = "crates/er-engine/src/ai/planted.rs";
        let tmp = tree(&[KEPT, planted], &[KEPT, AI]);
        let drain = prune(tmp.path()).unwrap();
        assert_eq!(drain.unlisted, [planted]);
        let written = std::fs::read_to_string(tmp.path().join(LIST_FILE)).unwrap();
        assert_eq!(written, format!("{KEPT}\n"));
        let after = check(tmp.path()).unwrap();
        assert!(after.stale.is_empty());
        assert_eq!(after.unlisted, [planted]);
    }

    #[test]
    fn the_list_is_read_one_path_per_line() {
        let list = parse("b.rs\n\n  a.rs  \n");
        assert_eq!(render(&list), "a.rs\nb.rs\n");
    }
}

//! ADR 0098

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use crate::attrs::is_cfg_test;

pub const SOURCE: &str = "crates/er-service/src";
pub const BUDGET_FILE: &str = "er-service-engine-imports.json";
const NEEDLE: &str = "er_engine::";

pub type Counts = BTreeMap<String, usize>;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Imports {
    pub over: Vec<(String, usize, usize)>,
    pub unbudgeted: Vec<(String, usize)>,
    pub stale: Vec<(String, usize, usize)>,
    pub pruned: Counts,
}

impl Imports {
    pub fn passes(&self) -> bool {
        self.over.is_empty() && self.unbudgeted.is_empty() && self.stale.is_empty()
    }
}

#[derive(Default)]
struct TestLines {
    ranges: Vec<(usize, usize)>,
}

impl TestLines {
    fn mark(&mut self, attrs: &[syn::Attribute], node: &impl Spanned) {
        if is_cfg_test(attrs) {
            let span = node.span();
            self.ranges.push((span.start().line, span.end().line));
        }
    }
}

impl<'ast> Visit<'ast> for TestLines {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        match crate::attrs::item_attrs(item) {
            Some(attrs) if is_cfg_test(attrs) => self.mark(attrs, item),
            _ => visit::visit_item(self, item),
        }
    }

    fn visit_impl_item(&mut self, item: &'ast syn::ImplItem) {
        let attrs = crate::attrs::impl_item_attrs(item);
        if is_cfg_test(attrs) {
            self.mark(attrs, item);
        } else {
            visit::visit_impl_item(self, item);
        }
    }
}

pub fn production_count(source: &str) -> anyhow::Result<usize> {
    let file = syn::parse_file(source).context("parsing source")?;
    let mut tests = TestLines::default();
    tests.visit_file(&file);
    Ok(source
        .lines()
        .enumerate()
        .filter(|(index, _)| {
            let line = index + 1;
            !tests.ranges.iter().any(|(a, b)| (*a..=*b).contains(&line))
        })
        .map(|(_, text)| text.matches(NEEDLE).count())
        .sum())
}

fn is_test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "tests.rs" || name.ends_with("_tests.rs"))
}

pub fn counts(root: &Path) -> anyhow::Result<Counts> {
    fn walk(root: &Path, dir: &Path, out: &mut Counts) -> anyhow::Result<()> {
        for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file()
                && path.extension().is_some_and(|e| e == "rs")
                && !is_test_file(&path)
            {
                let source = std::fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))?;
                let count = production_count(&source)
                    .with_context(|| format!("counting {}", path.display()))?;
                if count > 0 {
                    let rel = path.strip_prefix(root)?;
                    out.insert(rel.to_string_lossy().replace('\\', "/"), count);
                }
            }
        }
        Ok(())
    }
    let mut out = Counts::new();
    walk(root, &root.join(SOURCE), &mut out)?;
    Ok(out)
}

pub fn budget(root: &Path) -> anyhow::Result<Counts> {
    let path = root.join(BUDGET_FILE);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

pub fn render(budget: &Counts) -> anyhow::Result<String> {
    Ok(format!("{}\n", serde_json::to_string_pretty(budget)?))
}

pub fn evaluate(budget: &Counts, current: &Counts) -> Imports {
    let mut result = Imports::default();
    for (file, &now) in current {
        match budget.get(file) {
            None => result.unbudgeted.push((file.clone(), now)),
            Some(&allowed) if now > allowed => result.over.push((file.clone(), allowed, now)),
            Some(&allowed) if now < allowed => result.stale.push((file.clone(), allowed, now)),
            Some(_) => {}
        }
        if let Some(&allowed) = budget.get(file) {
            result.pruned.insert(file.clone(), now.min(allowed));
        }
    }
    for (file, &allowed) in budget {
        if !current.contains_key(file) {
            result.stale.push((file.clone(), allowed, 0));
        }
    }
    result
}

pub fn check(root: &Path) -> anyhow::Result<Imports> {
    Ok(evaluate(&budget(root)?, &counts(root)?))
}

pub fn prune(root: &Path) -> anyhow::Result<Imports> {
    let imports = check(root)?;
    let path = root.join(BUDGET_FILE);
    std::fs::write(&path, render(&imports.pruned)?)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(imports)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "crates/er-service/src/a.rs";
    const B: &str = "crates/er-service/src/b.rs";

    fn counts_of(entries: &[(&str, usize)]) -> Counts {
        entries.iter().map(|(f, n)| (f.to_string(), *n)).collect()
    }

    fn tree(files: &[(&str, &str)], budget: &[(&str, usize)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for (file, source) in files {
            let path = tmp.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, source).unwrap();
        }
        std::fs::write(
            tmp.path().join(BUDGET_FILE),
            render(&counts_of(budget)).unwrap(),
        )
        .unwrap();
        tmp
    }

    #[test]
    fn counts_every_reference_in_production_code() {
        let source = "use er_engine::a::B;\nfn f() { er_engine::c::d(); er_engine::e::f(); }\n";
        assert_eq!(production_count(source).unwrap(), 3);
    }

    #[test]
    fn a_cfg_test_module_is_not_counted() {
        let source = "use er_engine::a::B;\n#[cfg(test)]\nmod tests {\n    use er_engine::x::Y;\n    fn t() { er_engine::z(); }\n}\n";
        assert_eq!(production_count(source).unwrap(), 1);
    }

    #[test]
    fn a_cfg_test_impl_item_is_not_counted() {
        let source = "struct S;\nimpl S {\n    fn a(&self) { er_engine::a(); }\n    #[cfg(test)]\n    fn b(&self) { er_engine::b(); }\n}\n";
        assert_eq!(production_count(source).unwrap(), 1);
    }

    #[test]
    fn test_files_are_not_counted() {
        let tmp = tree(
            &[
                (A, "use er_engine::a::B;\n"),
                ("crates/er-service/src/tests.rs", "use er_engine::a::B;\n"),
                (
                    "crates/er-service/src/flow_tests.rs",
                    "use er_engine::a::B;\n",
                ),
            ],
            &[(A, 1)],
        );
        assert!(check(tmp.path()).unwrap().passes());
    }

    #[test]
    fn a_file_at_its_budget_passes() {
        let tmp = tree(&[(A, "use er_engine::a::B;\n")], &[(A, 1)]);
        assert!(check(tmp.path()).unwrap().passes());
    }

    #[test]
    fn a_rising_count_fails() {
        let tmp = tree(
            &[(A, "use er_engine::a::B;\nuse er_engine::c::D;\n")],
            &[(A, 1)],
        );
        let imports = check(tmp.path()).unwrap();
        assert!(!imports.passes());
        assert_eq!(imports.over, [(A.to_string(), 1, 2)]);
    }

    #[test]
    fn a_file_missing_from_the_budget_fails() {
        let tmp = tree(
            &[(A, "use er_engine::a::B;\n"), (B, "use er_engine::c::D;\n")],
            &[(A, 1)],
        );
        let imports = check(tmp.path()).unwrap();
        assert_eq!(imports.unbudgeted, [(B.to_string(), 1)]);
    }

    #[test]
    fn a_fallen_count_fails_as_stale() {
        let tmp = tree(&[(A, "use er_engine::a::B;\n")], &[(A, 3)]);
        let imports = check(tmp.path()).unwrap();
        assert!(!imports.passes());
        assert_eq!(imports.stale, [(A.to_string(), 3, 1)]);
    }

    #[test]
    fn a_file_without_references_or_gone_fails_as_stale() {
        let tmp = tree(&[(A, "fn f() {}\n")], &[(A, 2), (B, 1)]);
        let imports = check(tmp.path()).unwrap();
        assert_eq!(
            imports.stale,
            [(A.to_string(), 2, 0), (B.to_string(), 1, 0)]
        );
    }

    #[test]
    fn prune_shrinks_and_never_adds_or_raises() {
        let tmp = tree(
            &[
                (A, "use er_engine::a::B;\nuse er_engine::c::D;\n"),
                (B, "use er_engine::e::F;\n"),
            ],
            &[(A, 3), ("crates/er-service/src/gone.rs", 1)],
        );
        let before = prune(tmp.path()).unwrap();
        assert_eq!(before.unbudgeted, [(B.to_string(), 1)]);
        assert_eq!(budget(tmp.path()).unwrap(), counts_of(&[(A, 2)]));
        let after = check(tmp.path()).unwrap();
        assert!(after.stale.is_empty());
        assert_eq!(after.unbudgeted, [(B.to_string(), 1)]);
    }

    #[test]
    fn prune_does_not_raise_an_over_budget_file() {
        let tmp = tree(
            &[(A, "use er_engine::a::B;\nuse er_engine::c::D;\n")],
            &[(A, 1)],
        );
        prune(tmp.path()).unwrap();
        assert_eq!(budget(tmp.path()).unwrap(), counts_of(&[(A, 1)]));
    }
}

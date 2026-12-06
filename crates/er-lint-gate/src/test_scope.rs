use std::collections::{BTreeMap, BTreeSet};

use syn::{Item, ItemMod};

use crate::attrs::is_test_item;

struct Child {
    file: String,
    test: bool,
}

fn parent_dir(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn owns_its_dir(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    matches!(name, "mod.rs" | "lib.rs" | "main.rs") || parent_dir(file).ends_with("/src/bin")
}

fn module_dir(file: &str) -> String {
    if owns_its_dir(file) {
        parent_dir(file).to_string()
    } else {
        file.trim_end_matches(".rs").to_string()
    }
}

fn path_attr(item: &ItemMod) -> Option<String> {
    item.attrs.iter().find_map(|attr| {
        if !attr.path().is_ident("path") {
            return None;
        }
        let syn::Meta::NameValue(value) = &attr.meta else {
            return None;
        };
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(path),
            ..
        }) = &value.value
        else {
            return None;
        };
        Some(path.value())
    })
}

fn collect(
    items: &[Item],
    file: &str,
    dir: &str,
    inline: bool,
    test: bool,
    sources: &BTreeMap<String, String>,
    out: &mut Vec<Child>,
) {
    for item in items {
        let Item::Mod(module) = item else {
            continue;
        };
        let test = test || is_test_item(&module.attrs);
        let name = module.ident.to_string();
        if let Some((_, inner)) = &module.content {
            collect(
                inner,
                file,
                &format!("{dir}/{name}"),
                true,
                test,
                sources,
                out,
            );
            continue;
        }
        let candidates = match path_attr(module) {
            Some(path) if inline => vec![format!("{dir}/{path}")],
            Some(path) => vec![format!("{}/{path}", parent_dir(file))],
            None => vec![format!("{dir}/{name}.rs"), format!("{dir}/{name}/mod.rs")],
        };
        if let Some(child) = candidates.into_iter().find(|c| sources.contains_key(c)) {
            out.push(Child { file: child, test });
        }
    }
}

fn children(file: &str, source: &str, sources: &BTreeMap<String, String>) -> Vec<Child> {
    let Ok(parsed) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect(
        &parsed.items,
        file,
        &module_dir(file),
        false,
        false,
        sources,
        &mut out,
    );
    out
}

pub fn test_files(sources: &BTreeMap<String, String>) -> BTreeSet<String> {
    let edges: BTreeMap<&str, Vec<Child>> = sources
        .iter()
        .map(|(file, source)| (file.as_str(), children(file, source, sources)))
        .collect();
    let mut found: BTreeSet<String> = edges
        .values()
        .flatten()
        .filter(|child| child.test)
        .map(|child| child.file.clone())
        .collect();
    let mut queue: Vec<String> = found.iter().cloned().collect();
    while let Some(file) = queue.pop() {
        for child in edges.get(file.as_str()).into_iter().flatten() {
            if found.insert(child.file.clone()) {
                queue.push(child.file.clone());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files
            .iter()
            .map(|(file, source)| (file.to_string(), source.to_string()))
            .collect()
    }

    #[test]
    fn a_file_declared_under_cfg_test_is_test_code() {
        let sources = tree(&[
            (
                "crates/a/src/lib.rs",
                "mod live;\n#[cfg(test)]\nmod live_tests;",
            ),
            ("crates/a/src/live.rs", ""),
            ("crates/a/src/live_tests.rs", ""),
        ]);
        assert_eq!(
            test_files(&sources),
            BTreeSet::from(["crates/a/src/live_tests.rs".to_string()])
        );
    }

    #[test]
    fn a_child_of_a_test_file_is_test_code() {
        let sources = tree(&[
            ("crates/a/src/main.rs", "#[cfg(test)]\nmod tests;"),
            ("crates/a/src/tests/mod.rs", "mod helpers;"),
            ("crates/a/src/tests/helpers.rs", "mod deep;"),
            ("crates/a/src/tests/helpers/deep.rs", ""),
        ]);
        assert_eq!(
            test_files(&sources),
            BTreeSet::from([
                "crates/a/src/tests/mod.rs".to_string(),
                "crates/a/src/tests/helpers.rs".to_string(),
                "crates/a/src/tests/helpers/deep.rs".to_string(),
            ])
        );
    }

    #[test]
    fn a_non_mod_rs_file_owns_a_directory_named_after_it() {
        let sources = tree(&[
            ("crates/a/src/lib.rs", "mod service;"),
            ("crates/a/src/service.rs", "#[cfg(test)]\nmod parity;"),
            ("crates/a/src/service/parity.rs", ""),
        ]);
        assert_eq!(
            test_files(&sources),
            BTreeSet::from(["crates/a/src/service/parity.rs".to_string()])
        );
    }

    #[test]
    fn a_path_attribute_is_followed() {
        let sources = tree(&[
            ("crates/a/src/lib.rs", "mod flows;"),
            (
                "crates/a/src/flows.rs",
                "#[cfg(test)]\n#[path = \"flow_tests/mod.rs\"]\nmod flow_tests;",
            ),
            ("crates/a/src/flow_tests/mod.rs", "mod driver;"),
            ("crates/a/src/flow_tests/driver.rs", ""),
        ]);
        assert_eq!(
            test_files(&sources),
            BTreeSet::from([
                "crates/a/src/flow_tests/mod.rs".to_string(),
                "crates/a/src/flow_tests/driver.rs".to_string(),
            ])
        );
    }

    #[test]
    fn an_inline_cfg_test_module_marks_its_out_of_line_children() {
        let sources = tree(&[
            (
                "crates/a/src/lib.rs",
                "#[cfg(test)]\nmod tests { mod fixtures; }",
            ),
            ("crates/a/src/tests/fixtures.rs", ""),
        ]);
        assert_eq!(
            test_files(&sources),
            BTreeSet::from(["crates/a/src/tests/fixtures.rs".to_string()])
        );
    }

    #[test]
    fn a_test_support_module_is_production_code() {
        let sources = tree(&[
            (
                "crates/a/src/lib.rs",
                "#[cfg(any(test, feature = \"test-support\"))]\npub mod test_support;",
            ),
            ("crates/a/src/test_support.rs", ""),
        ]);
        assert!(test_files(&sources).is_empty());
    }
}

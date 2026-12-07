//! ADR 0048

use glob::{MatchOptions, Pattern};
use std::collections::BTreeMap;

const MATCH_OPTIONS: MatchOptions = MatchOptions {
    case_sensitive: true,
    require_literal_separator: true,
    require_literal_leading_dot: false,
};

pub fn is_pattern(key: &str) -> bool {
    key.contains(['*', '?', '['])
}

const PATTERN_CACHE_CAP: usize = 512;

thread_local! {
    static PATTERNS: std::cell::RefCell<std::collections::HashMap<String, Option<Pattern>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    #[cfg(test)]
    static COMPILES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn matches_pattern(pattern: &str, target: &str) -> bool {
    PATTERNS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(pattern) {
            if cache.len() >= PATTERN_CACHE_CAP {
                cache.clear();
            }
            #[cfg(test)]
            COMPILES.with(|c| c.set(c.get() + 1));
            cache.insert(pattern.to_string(), Pattern::new(pattern).ok());
        }
        cache
            .get(pattern)
            .and_then(Option::as_ref)
            .is_some_and(|p| p.matches_with(target, MATCH_OPTIONS))
    })
}

pub fn matching_rule<'a, T>(
    rules: &'a BTreeMap<String, String>,
    path: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<(&'a str, T)> {
    matching_entry(rules, path, |value: &String| parse(value)).map(|(key, _, parsed)| (key, parsed))
}

pub fn matching_entry<'a, V, T>(
    rules: &'a BTreeMap<String, V>,
    path: &str,
    parse: impl Fn(&V) -> Option<T>,
) -> Option<(&'a str, &'a V, T)> {
    let exact = || {
        let (key, value) = rules.get_key_value(path)?;
        Some((key.as_str(), value, parse(value)?))
    };
    let glob = || pattern_rule(rules, path, true, &parse);
    let file_type = || {
        let basename = path.rsplit(['/', '\\']).next().unwrap_or(path);
        pattern_rule(rules, basename, false, &parse)
    };
    exact().or_else(glob).or_else(file_type)
}

pub fn matching_entries<'a, V>(
    rules: &'a BTreeMap<String, V>,
    path: &str,
) -> Vec<(&'a str, &'a V)> {
    let basename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    rules
        .iter()
        .filter(|(key, _)| {
            key.as_str() == path
                || (is_pattern(key)
                    && matches_pattern(key, if key.contains('/') { path } else { basename }))
        })
        .map(|(key, value)| (key.as_str(), value))
        .collect()
}

fn pattern_rule<'a, V, T>(
    rules: &'a BTreeMap<String, V>,
    target: &str,
    path_shaped: bool,
    parse: &impl Fn(&V) -> Option<T>,
) -> Option<(&'a str, &'a V, T)> {
    let (key, value) = rules
        .iter()
        .filter(|(key, _)| is_pattern(key) && key.contains('/') == path_shaped)
        .filter(|(key, _)| matches_pattern(key, target))
        .max_by_key(|(key, _)| key.len())?;
    Some((key.as_str(), value, parse(value)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_entries_agrees_with_matching_entry_on_each_tier() {
        let rules = BTreeMap::from([
            ("a/exact.rs".to_string(), "x".to_string()),
            ("src/**".to_string(), "x".to_string()),
            ("*.sql".to_string(), "x".to_string()),
            ("docs/*.md".to_string(), "x".to_string()),
        ]);
        for path in [
            "a/exact.rs",
            "src/deep/f.rs",
            "db/x.sql",
            "docs/r.md",
            "none.txt",
        ] {
            let one = matching_entry(&rules, path, |v| Some(v.clone())).map(|(k, _, _)| k);
            let all: Vec<&str> = matching_entries(&rules, path)
                .into_iter()
                .map(|(k, _)| k)
                .collect();
            assert_eq!(one.is_some(), !all.is_empty(), "{path}");
            if let Some(k) = one {
                assert!(all.contains(&k), "{path}");
            }
        }
        let both = matching_entries(&rules, "src/x.sql");
        assert_eq!(both.len(), 2);
    }

    #[test]
    fn each_rule_key_compiles_once_across_many_paths() {
        let rules = BTreeMap::from([
            ("src/api/**".to_string(), "generated".to_string()),
            ("*.gen.ts".to_string(), "generated".to_string()),
        ]);
        let before = COMPILES.with(std::cell::Cell::get);
        for i in 0..1_000 {
            let path = format!("src/feature/file{i}.ts");
            assert!(matching_rule(&rules, &path, |v| Some(v.to_string())).is_none());
        }
        assert_eq!(
            matching_rule(&rules, "src/api/a.ts", |v| Some(v.to_string())),
            Some(("src/api/**", "generated".to_string()))
        );
        assert_eq!(COMPILES.with(std::cell::Cell::get) - before, 2);
    }

    #[test]
    fn an_invalid_pattern_is_cached_as_matching_nothing() {
        let rules = BTreeMap::from([("src/[**".to_string(), "test".to_string())]);
        assert!(matching_rule(&rules, "src/[a", |v| Some(v.to_string())).is_none());
        assert!(matching_rule(&rules, "src/[b", |v| Some(v.to_string())).is_none());
    }
}

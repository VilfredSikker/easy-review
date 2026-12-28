use glob::{MatchOptions, Pattern};
use std::fmt;

pub const MAX_PATTERN_LEN: usize = 500;
pub const MAX_EXPANSIONS: usize = 256;

const MATCH_OPTIONS: MatchOptions = MatchOptions {
    case_sensitive: true,
    require_literal_separator: true,
    require_literal_leading_dot: false,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteError {
    Empty,
    TooLong,
    TooManyExpansions,
    UnbalancedBrace,
    Glob(&'static str),
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the pattern is empty"),
            Self::TooLong => write!(f, "the pattern is longer than {MAX_PATTERN_LEN} characters"),
            Self::TooManyExpansions => write!(
                f,
                "the braces expand to more than {MAX_EXPANSIONS} patterns"
            ),
            Self::UnbalancedBrace => f.write_str("a brace has no partner"),
            Self::Glob(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for RouteError {}

pub fn expand_braces(pattern: &str) -> Result<Vec<String>, RouteError> {
    if pattern.is_empty() {
        return Err(RouteError::Empty);
    }
    if pattern.chars().count() > MAX_PATTERN_LEN {
        return Err(RouteError::TooLong);
    }
    let mut done = Vec::new();
    let mut pending = vec![pattern.to_string()];
    while let Some(current) = pending.pop() {
        let Some((head, body, tail)) = innermost_braces(&current) else {
            if current.contains(['{', '}']) {
                return Err(RouteError::UnbalancedBrace);
            }
            if !done.contains(&current) {
                done.push(current);
            }
            continue;
        };
        let alternatives = body.split(',').rev();
        pending.extend(alternatives.map(|alt| format!("{head}{alt}{tail}")));
        if done.len() + pending.len() > MAX_EXPANSIONS {
            return Err(RouteError::TooManyExpansions);
        }
    }
    Ok(done)
}

fn innermost_braces(pattern: &str) -> Option<(&str, &str, &str)> {
    pattern.match_indices('}').find_map(|(close, brace)| {
        let (head, body) = pattern.get(..close)?.rsplit_once('{')?;
        Some((head, body, pattern.get(close + brace.len()..)?))
    })
}

// ADR 0130
fn compile(pattern: &str) -> Result<Vec<Pattern>, RouteError> {
    expand_braces(pattern)?
        .iter()
        .map(|expanded| {
            let literal_brackets: String = expanded
                .chars()
                .map(|c| match c {
                    '[' | ']' => format!("[{c}]"),
                    _ => c.to_string(),
                })
                .collect();
            Pattern::new(&literal_brackets).map_err(|error| RouteError::Glob(error.msg))
        })
        .collect()
}

pub fn validate(pattern: &str) -> Result<(), RouteError> {
    compile(pattern).map(drop)
}

fn matches(patterns: &[Pattern], path: &str) -> bool {
    let folders = path
        .match_indices('/')
        .filter_map(|(end, _)| path.get(..end));
    folders.chain([path]).any(|target| {
        patterns
            .iter()
            .any(|p| p.matches_with(target, MATCH_OPTIONS))
    })
}

// ADR 0130
fn specificity(pattern: &str) -> (bool, usize) {
    let fixed = pattern.split(['*', '?', '{']).next().unwrap_or_default();
    (fixed.len() == pattern.len(), fixed.chars().count())
}

#[derive(Debug, Clone, Default)]
pub struct RouteSet(Vec<Pattern>);

impl RouteSet {
    pub fn new(routes: &[String]) -> Self {
        Self(
            routes
                .iter()
                .filter_map(|route| compile(route).ok())
                .flatten()
                .collect(),
        )
    }

    pub fn matches(&self, path: &str) -> bool {
        matches(&self.0, path)
    }
}

#[derive(Debug, Clone)]
pub struct RouteTable<O> {
    routes: Vec<((bool, usize), O, Vec<Pattern>)>,
}

impl<O> Default for RouteTable<O> {
    fn default() -> Self {
        Self { routes: Vec::new() }
    }
}

impl<O: Clone> RouteTable<O> {
    pub fn new<R: AsRef<[String]>>(routes_by_owner: &[(O, R)]) -> Self {
        Self::from_owners(
            routes_by_owner
                .iter()
                .map(|(owner, routes)| (owner.clone(), routes.as_ref())),
        )
    }
}

impl<O> RouteTable<O> {
    pub fn from_owners<'r, I>(routes_by_owner: I) -> Self
    where
        I: IntoIterator<Item = (O, &'r [String])>,
        O: Clone,
    {
        let routes = routes_by_owner
            .into_iter()
            .flat_map(|(owner, routes)| {
                routes.iter().filter_map(move |route| {
                    compile(route)
                        .ok()
                        .map(|patterns| (specificity(route), owner.clone(), patterns))
                })
            })
            .collect();
        Self { routes }
    }

    pub fn owner_of(&self, path: &str) -> Option<&O> {
        let mut best: Option<((bool, usize), &O)> = None;
        for (score, owner, patterns) in &self.routes {
            if best.is_some_and(|(top, _)| *score <= top) {
                continue;
            }
            if matches(patterns, path) {
                best = Some((*score, owner));
            }
        }
        best.map(|(_, owner)| owner)
    }
}

pub fn owner_of<'a, O, R: AsRef<[String]>>(
    path: &str,
    routes_by_owner: &'a [(O, R)],
) -> Option<&'a O> {
    let mut best: Option<((bool, usize), &O)> = None;
    for (owner, routes) in routes_by_owner {
        for route in routes.as_ref() {
            let score = specificity(route);
            if best.is_some_and(|(top, _)| score <= top) {
                continue;
            }
            if compile(route).is_ok_and(|patterns| matches(&patterns, path)) {
                best = Some((score, owner));
            }
        }
    }
    best.map(|(_, owner)| owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[(&'static str, &[&str])]) -> Vec<(&'static str, Vec<String>)> {
        rows.iter()
            .map(|(owner, routes)| (*owner, routes.iter().map(ToString::to_string).collect()))
            .collect()
    }

    fn owners<'a>(table: &'a [(&'static str, Vec<String>)], paths: &[&str]) -> Vec<&'a str> {
        paths
            .iter()
            .map(|path| owner_of(path, table).copied().unwrap_or("unassigned"))
            .collect()
    }

    #[test]
    fn a_built_table_answers_each_path_as_the_one_shot_lookup_does() {
        let table = table(&[
            ("broad", &["src/**", "{bad"]),
            ("narrow", &["src/web/{a,b}.ts"]),
            ("exact", &["src/api/main.rs"]),
            ("tie", &["src/**"]),
        ]);
        let built = RouteTable::new(&table);
        for path in [
            "src/api/main.rs",
            "src/api/lib.rs",
            "src/web/a.ts",
            "src/other.rs",
            "docs/x.md",
        ] {
            assert_eq!(built.owner_of(path), owner_of(path, &table), "{path}");
        }
        assert_eq!(built.owner_of("src/api/main.rs"), Some(&"exact"));
        assert_eq!(built.owner_of("src/web/a.ts"), Some(&"narrow"));
        assert_eq!(built.owner_of("src/other.rs"), Some(&"broad"));
        assert_eq!(built.owner_of("docs/x.md"), None);
    }

    #[test]
    fn braces_expand_in_order_including_nested_ones() {
        assert_eq!(
            expand_braces("{a,b}/**").unwrap(),
            ["a/**", "b/**"].map(String::from)
        );
        assert_eq!(
            expand_braces("src/{a,b{c,d}}.ts").unwrap(),
            ["src/a.ts", "src/bc.ts", "src/bd.ts"].map(String::from)
        );
    }

    #[test]
    fn a_braced_route_owns_every_alternative_and_nothing_else() {
        let t = table(&[("ledger", &["{a,b}/**"])]);
        assert_eq!(
            owners(&t, &["a/x.rs", "b/deep/y.rs", "c/z.rs"]),
            ["ledger", "ledger", "unassigned"]
        );
    }

    #[test]
    fn a_star_stays_in_its_folder_and_ties_with_a_double_star_go_to_the_first_declared() {
        let narrow_first = table(&[("files", &["dir/*.ts"]), ("tree", &["dir/**"])]);
        assert_eq!(
            owners(&narrow_first, &["dir/a.ts", "dir/sub/b.ts", "dir/c.rs"]),
            ["files", "tree", "tree"]
        );
        let broad_first = table(&[("tree", &["dir/**"]), ("files", &["dir/*.ts"])]);
        assert_eq!(owners(&broad_first, &["dir/a.ts"]), ["tree"]);
    }

    #[test]
    fn invalid_patterns_are_refused_and_own_nothing() {
        for (pattern, expected) in [
            ("", RouteError::Empty),
            ("src/{a,b/**", RouteError::UnbalancedBrace),
            ("src/a}/**", RouteError::UnbalancedBrace),
        ] {
            assert_eq!(validate(pattern), Err(expected), "{pattern}");
        }
        for pattern in ["src/***", "src/a**", "{src,a**}/x"] {
            assert!(
                matches!(validate(pattern), Err(RouteError::Glob(_))),
                "{pattern}"
            );
        }
        assert_eq!(
            validate(&"a".repeat(MAX_PATTERN_LEN + 1)),
            Err(RouteError::TooLong)
        );
        assert_eq!(
            validate(&"{a,b}".repeat(9)),
            Err(RouteError::TooManyExpansions)
        );
        assert!(validate(&"{a,b}".repeat(8)).is_ok());
        let t = table(&[("broken", &["src/a**"]), ("ledger", &["src/**"])]);
        assert_eq!(owners(&t, &["src/a.rs"]), ["ledger"]);
    }

    #[test]
    fn the_most_specific_route_wins_whatever_order_parts_are_declared() {
        let t = table(&[
            ("client", &["lib/api/**"]),
            ("types", &["lib/api/types.ts"]),
            ("sub", &["lib/api/sub/**"]),
        ]);
        assert_eq!(
            owners(
                &t,
                &[
                    "lib/api/client.ts",
                    "lib/api/types.ts",
                    "lib/api/sub/deep.ts"
                ]
            ),
            ["client", "types", "sub"]
        );
    }

    #[test]
    fn an_exact_path_with_brackets_beats_a_broader_glob_listed_first() {
        let t = table(&[
            ("items", &["src/routes/items/**"]),
            ("item", &["src/routes/items/[id]/+page.svelte"]),
        ]);
        assert_eq!(
            owners(
                &t,
                &[
                    "src/routes/items/[id]/+page.svelte",
                    "src/routes/items/+page.svelte",
                    "src/routes/items/i/+page.svelte",
                ]
            ),
            ["item", "items", "items"]
        );
    }

    #[test]
    fn declared_parts_expand_braces() {
        let t = table(&[("ui", &["src/{a,b}/**"]), ("core", &["src/c/**"])]);
        assert_eq!(
            owners(&t, &["src/a/x.ts", "src/b/y.ts", "src/c/z.ts"]),
            ["ui", "ui", "core"]
        );
    }

    #[test]
    fn globs_keep_the_extractors_meaning_and_a_path_route_owns_its_folder() {
        let t = table(&[
            ("deep", &["src/**/c.ts"]),
            ("one", &["src/*.ts"]),
            ("q", &["src/x?.ts"]),
            ("lib", &["lib"]),
            ("rest", &["src/**"]),
        ]);
        assert_eq!(
            owners(
                &t,
                &[
                    "src/a/b/c.ts",
                    "src/a/d.ts",
                    "src/e.ts",
                    "src/x1.ts",
                    "src/x12.ts",
                    "lib/deep/one.ts",
                    "lib/two.ts",
                ]
            ),
            ["deep", "rest", "one", "q", "one", "lib", "lib"]
        );
    }

    #[test]
    fn a_single_star_route_does_not_reach_into_a_deeper_folder() {
        let t = table(&[("codegen", &["src/codegen/*.ts"])]);
        assert_eq!(
            owners(&t, &["src/codegen/b.ts", "src/codegen/deep/c.ts"]),
            ["codegen", "unassigned"]
        );
    }
}

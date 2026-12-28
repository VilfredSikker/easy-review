use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::{SyntaxDefinition, SyntaxSet};

#[derive(Debug, Clone)]
pub struct HighlightSpan {
    pub text: String,
    pub color: String,
}

#[derive(Debug, Clone)]
struct CachedLine {
    spans: Vec<(String, String)>,
    access_gen: u64,
}

fn cache_key(line: &str, filename: &str, first_line: Option<&str>, theme_name: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    line.hash(&mut hasher);
    filename.hash(&mut hasher);
    first_line.hash(&mut hasher);
    theme_name.hash(&mut hasher);
    hasher.finish()
}

pub const MAX_HIGHLIGHT_CHARS: usize = 2_000;

pub fn clip_chars(line: &str, max: usize) -> &str {
    if line.len() <= max {
        return line;
    }
    line.char_indices()
        .nth(max)
        .and_then(|(end, _)| line.get(..end))
        .unwrap_or(line)
}

const MAX_CACHE_SIZE: usize = 10_000;
const EVICT_COUNT: usize = MAX_CACHE_SIZE / 4;

pub struct Highlighter {
    syntax_set: &'static SyntaxSet,
    theme_set: &'static ThemeSet,
    cache: HashMap<u64, CachedLine>,
    gen: u64,
    file_sniff: HashMap<String, Option<String>>,
    #[cfg(test)]
    pub longest_parsed: usize,
    #[cfg(test)]
    pub bytes_parsed: usize,
}

static THEMES: LazyLock<ThemeSet> = LazyLock::new(|| {
    let mut theme_set = ThemeSet::load_defaults();
    let extra: ThemeSet = (&two_face::theme::extra()).into();
    theme_set.themes.extend(extra.themes);
    theme_set
});

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(|| {
    let mut builder = two_face::syntax::extra_newlines().into_builder();
    const SVELTE_SYNTAX: &str = include_str!("syntaxes/Svelte.sublime-syntax");
    if let Ok(def) = SyntaxDefinition::load_from_str(SVELTE_SYNTAX, true, None) {
        builder.add(def);
    }
    builder.build()
});

impl Highlighter {
    pub fn new() -> Self {
        Self {
            syntax_set: &SYNTAXES,
            theme_set: &THEMES,
            cache: HashMap::new(),
            gen: 0,
            file_sniff: HashMap::new(),
            #[cfg(test)]
            longest_parsed: 0,
            #[cfg(test)]
            bytes_parsed: 0,
        }
    }

    #[expect(
        clippy::expect_used,
        reason = "the theme set starts from syntect's bundled defaults, which are never empty"
    )]
    pub fn highlight_line(
        &mut self,
        line: &str,
        filename: &str,
        first_line: Option<&str>,
        theme_name: &str,
    ) -> Vec<HighlightSpan> {
        if clip_chars(line, MAX_HIGHLIGHT_CHARS).len() < line.len() {
            return vec![HighlightSpan {
                text: line.to_string(),
                color: String::new(),
            }];
        }
        let key = cache_key(line, filename, first_line, theme_name);

        if let Some(cached) = self.cache.get(&key) {
            return cached
                .spans
                .iter()
                .map(|(t, c)| HighlightSpan {
                    text: t.clone(),
                    color: c.clone(),
                })
                .collect();
        }

        let ext_lower = filename.rsplit('.').next().map(|s| s.to_ascii_lowercase());
        let force_ts = matches!(
            ext_lower.as_deref(),
            Some("ts" | "tsx" | "cts" | "mts" | "svelte" | "vue" | "astro")
        );
        let path = std::path::Path::new(filename);
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let raw_ext = path.extension().and_then(|x| x.to_str()).unwrap_or("");
        let by_name = if file_name.is_empty() {
            None
        } else {
            self.syntax_set.find_syntax_by_extension(file_name)
        };
        let by_ext = if raw_ext.is_empty() {
            None
        } else {
            self.syntax_set.find_syntax_by_extension(raw_ext)
        };

        let mut syntax = if force_ts {
            self.syntax_set
                .find_syntax_by_extension("ts")
                .or_else(|| self.syntax_set.find_syntax_by_name("TypeScript"))
        } else {
            None
        }
        .or(by_name)
        .or(by_ext);

        if let (None, Some(first)) = (syntax, first_line) {
            syntax = match self.file_sniff.get(filename) {
                Some(name) => name
                    .as_deref()
                    .and_then(|n| self.syntax_set.find_syntax_by_name(n)),
                None => {
                    let name = self
                        .syntax_set
                        .find_syntax_by_first_line(first)
                        .map(|s| s.name.clone());
                    self.file_sniff.insert(filename.to_string(), name.clone());
                    name.as_deref()
                        .and_then(|n| self.syntax_set.find_syntax_by_name(n))
                }
            };
        }

        let syntax = syntax
            .or_else(|| {
                ext_lower
                    .as_deref()
                    .and_then(|ext| self.syntax_set.find_syntax_by_extension(ext))
            })
            .unwrap_or_else(|| self.syntax_set.find_syntax_plain_text());

        let theme = self
            .theme_set
            .themes
            .get(theme_name)
            .or_else(|| self.theme_set.themes.get("OneHalfDark"))
            .unwrap_or_else(|| {
                self.theme_set
                    .themes
                    .values()
                    .next()
                    .expect("bundled themes are never empty")
            });

        let mut hl = HighlightLines::new(syntax, theme);
        let input = if line.ends_with('\n') {
            line.to_string()
        } else {
            format!("{}\n", line)
        };

        #[cfg(test)]
        {
            self.longest_parsed = self.longest_parsed.max(input.len());
            self.bytes_parsed += input.len();
        }
        match hl.highlight_line(&input, self.syntax_set) {
            Ok(ranges) => {
                self.gen += 1;
                let current_gen = self.gen;

                let spans: Vec<(String, String)> = ranges
                    .iter()
                    .map(|(style, text)| {
                        let text = text.trim_end_matches('\n').to_string();
                        let color = format!(
                            "#{:02x}{:02x}{:02x}",
                            style.foreground.r, style.foreground.g, style.foreground.b
                        );
                        (text, color)
                    })
                    .collect();

                let result = spans
                    .iter()
                    .map(|(t, c)| HighlightSpan {
                        text: t.clone(),
                        color: c.clone(),
                    })
                    .collect();

                if self.cache.len() >= MAX_CACHE_SIZE {
                    let mut entries: Vec<(u64, u64)> =
                        self.cache.iter().map(|(k, v)| (*k, v.access_gen)).collect();
                    entries.sort_unstable_by_key(|&(_, g)| g);
                    for (k, _) in entries.into_iter().take(EVICT_COUNT) {
                        self.cache.remove(&k);
                    }
                }

                self.cache.insert(
                    key,
                    CachedLine {
                        spans,
                        access_gen: current_gen,
                    },
                );
                result
            }
            Err(_) => vec![HighlightSpan {
                text: line.to_string(),
                color: String::new(),
            }],
        }
    }
}

impl Default for Highlighter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ts_keywords_highlighted_in_unit_test() {
        let mut h = Highlighter::new();
        let spans = h.highlight_line(
            "import { foo } from './bar';",
            "something.unit.test.ts",
            None,
            "OneHalfDark",
        );
        let mut colors: Vec<(String, String)> = Vec::new();
        for s in &spans {
            colors.push((s.text.clone(), s.color.clone()));
        }
        println!("=== .unit.test.ts spans ===");
        for (t, c) in &colors {
            println!("  {:?} => {}", t, c);
        }
        let distinct: std::collections::HashSet<_> =
            colors.iter().map(|(_, c)| c.as_str()).collect();
        assert!(
            distinct.len() > 2,
            "expected multiple distinct colors, got: {:?}",
            distinct
        );
    }

    #[test]
    fn ts_keywords_highlighted_in_svelte_script() {
        let mut h = Highlighter::new();
        let spans = h.highlight_line(
            "  import { foo } from './bar';",
            "Component.svelte",
            None,
            "OneHalfDark",
        );
        println!("=== Component.svelte (import line) spans ===");
        for s in &spans {
            println!("  {:?} => {}", s.text, s.color);
        }
        let distinct: std::collections::HashSet<_> =
            spans.iter().map(|s| s.color.as_str()).collect();
        assert!(
            distinct.len() > 2,
            "expected Svelte fallback to give TS-like highlighting, got: {:?}",
            distinct
        );
    }

    #[test]
    fn first_line_sniff_is_memoised_per_filename() {
        let name = "script_without_extension";
        let shebang = Some("#!/usr/bin/env python");

        let mut h = Highlighter::new();
        let first = h.highlight_line("def foo():", name, shebang, "OneHalfDark");
        assert!(
            first.len() > 1,
            "the first-line sniff should have resolved a real syntax, got {:?}",
            first.iter().map(|s| &s.text).collect::<Vec<_>>()
        );
        assert_eq!(h.file_sniff.len(), 1, "one filename memoised");

        let second = h.highlight_line("class Bar:", name, Some("#!/bin/sh"), "OneHalfDark");
        assert!(
            second.len() > 1,
            "the sniffed syntax must be memoised per filename; got {:?}",
            second.iter().map(|s| &s.text).collect::<Vec<_>>()
        );
        assert_eq!(h.file_sniff.len(), 1, "still one filename memoised");
    }

    #[test]
    fn first_line_sniff_reads_no_disk() {
        let dir = tempfile::tempdir().unwrap();
        let on_disk = dir.path().join("script_on_disk");
        std::fs::write(&on_disk, "#!/usr/bin/env python\n").unwrap();
        let on_disk = on_disk.to_string_lossy().to_string();

        let mut h = Highlighter::new();
        let without_first_line = h.highlight_line("def foo():", &on_disk, None, "OneHalfDark");
        assert_eq!(
            without_first_line.len(),
            1,
            "a shebang file on disk with no first line held is plain text, got {:?}",
            without_first_line
                .iter()
                .map(|s| &s.text)
                .collect::<Vec<_>>()
        );
        assert!(
            h.file_sniff.is_empty(),
            "nothing memoised without a first line"
        );

        let missing = "/nonexistent/er-test/script_without_extension";
        let with_first_line = h.highlight_line(
            "def foo():",
            missing,
            Some("#!/usr/bin/env python"),
            "OneHalfDark",
        );
        assert!(
            with_first_line.len() > 1,
            "a path that does not exist resolves by the first line held, got {:?}",
            with_first_line.iter().map(|s| &s.text).collect::<Vec<_>>()
        );
    }

    #[test]
    fn ts_file_extension_resolved() {
        let h = Highlighter::new();
        let s = h.syntax_set.find_syntax_by_extension("ts");
        assert!(s.is_some(), "TypeScript not found by .ts extension");
        let s = s.unwrap();
        println!("ts extension → {} (scope: {})", s.name, s.scope);
    }

    #[test]
    fn unit_ts_file_highlights() {
        let mut h = Highlighter::new();
        let spans = h.highlight_line(
            "import { describe } from 'vitest';",
            "experiment-template-resolution.unit.ts",
            None,
            "OneHalfDark",
        );
        println!("=== .unit.ts spans ===");
        for s in &spans {
            println!("  {:?} => {}", s.text, s.color);
        }
        let distinct: std::collections::HashSet<_> =
            spans.iter().map(|s| s.color.as_str()).collect();
        assert!(distinct.len() > 2, "got colors: {:?}", distinct);
    }
}

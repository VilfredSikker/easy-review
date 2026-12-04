//! Aggregate add/delete line counts by [`FileKind`](super::file_kind::FileKind).

use super::file_kind::{classify_path, FileKind};
use super::parse::DiffFileHeader;
use std::collections::BTreeMap;

/// Per-kind and total line change stats for a diff.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffKindStats {
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
}

impl DiffKindStats {
    pub const fn lines_changed(&self) -> usize {
        self.additions.saturating_add(self.deletions)
    }

    const fn absorb(&mut self, adds: usize, dels: usize) {
        self.files += 1;
        self.additions += adds;
        self.deletions += dels;
    }
}

/// Full breakdown of a PR/diff into production vs noise buckets.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProdDiffStats {
    pub total: DiffKindStats,
    pub production: DiffKindStats,
    pub test: DiffKindStats,
    pub storybook: DiffKindStats,
    pub generated: DiffKindStats,
    pub docs: DiffKindStats,
    /// Per-path breakdown (path → kind + adds/dels). Useful for MCP detail views.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileDiffStat>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileDiffStat {
    pub path: String,
    pub kind: FileKind,
    pub additions: usize,
    pub deletions: usize,
}

impl ProdDiffStats {
    /// Build stats from header-only scan results (no hunk allocation).
    pub fn from_headers(headers: &[DiffFileHeader]) -> Self {
        let mut out = Self::default();
        for h in headers {
            out.push_file(&h.path, h.adds, h.dels);
        }
        out
    }

    /// Build stats from a raw unified diff string.
    pub fn from_raw_diff(raw: &str) -> Self {
        Self::from_headers(&super::parse_diff_headers(raw))
    }

    /// Totals only, no per-file list, with the caller's classifier — the
    /// header path, where a repo's `[file_kinds]` overrides apply and the
    /// per-file breakdown would be an allocation per refresh nobody reads.
    pub fn summarize<'a>(
        files: impl IntoIterator<Item = (&'a str, usize, usize)>,
        classify: impl Fn(&str) -> FileKind,
    ) -> Self {
        let mut out = Self::default();
        for (path, adds, dels) in files {
            out.tally(classify(path), adds, dels);
        }
        out
    }

    fn push_file(&mut self, path: &str, adds: usize, dels: usize) {
        let kind = classify_path(path);
        self.tally(kind, adds, dels);
        self.files.push(FileDiffStat {
            path: path.to_string(),
            kind,
            additions: adds,
            deletions: dels,
        });
    }

    fn tally(&mut self, kind: FileKind, adds: usize, dels: usize) {
        self.total.absorb(adds, dels);
        match kind {
            FileKind::Production => self.production.absorb(adds, dels),
            FileKind::Test => self.test.absorb(adds, dels),
            FileKind::Storybook => self.storybook.absorb(adds, dels),
            FileKind::Generated => self.generated.absorb(adds, dels),
            FileKind::Docs => self.docs.absorb(adds, dels),
        }
    }

    /// Compact summary without the per-file list (cheaper over MCP).
    #[must_use]
    pub fn summary_only(&self) -> Self {
        Self {
            total: self.total.clone(),
            production: self.production.clone(),
            test: self.test.clone(),
            storybook: self.storybook.clone(),
            generated: self.generated.clone(),
            docs: self.docs.clone(),
            files: Vec::new(),
        }
    }

    /// Counts keyed by kind name for JSON-friendly tooling.
    pub fn by_kind(&self) -> BTreeMap<&'static str, DiffKindStats> {
        BTreeMap::from([
            ("production", self.production.clone()),
            ("test", self.test.clone()),
            ("storybook", self.storybook.clone()),
            ("generated", self.generated.clone()),
            ("docs", self.docs.clone()),
        ])
    }

    /// Top production files by changed lines (adds+dels), descending.
    pub fn production_hotspots(&self, limit: usize) -> Vec<FileDiffStat> {
        let mut files: Vec<_> = self
            .files
            .iter()
            .filter(|f| f.kind == FileKind::Production)
            .cloned()
            .collect();
        files.sort_by(|a, b| {
            let la = a.additions.saturating_add(a.deletions);
            let lb = b.additions.saturating_add(b.deletions);
            lb.cmp(&la).then_with(|| a.path.cmp(&b.path))
        });
        files.truncate(limit.max(1));
        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_production_from_noise() {
        let raw = "\
diff --git a/src/main.rs b/src/main.rs
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,1 +1,2 @@
 fn main() {}
+println!(\"hi\");
diff --git a/src/main.test.ts b/src/main.test.ts
--- a/src/main.test.ts
+++ b/src/main.test.ts
@@ -1,0 +1,3 @@
+test('x', () => {});
+expect(1).toBe(1);
+// end
diff --git a/Button.stories.tsx b/Button.stories.tsx
--- a/Button.stories.tsx
+++ b/Button.stories.tsx
@@ -1,0 +1,1 @@
+export default {};
diff --git a/Cargo.lock b/Cargo.lock
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -1,0 +1,2 @@
+a
+b
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -1,0 +1,1 @@
+# hi
";
        let stats = ProdDiffStats::from_raw_diff(raw);
        assert_eq!(stats.production.additions, 1);
        assert_eq!(stats.test.additions, 3);
        assert_eq!(stats.storybook.additions, 1);
        assert_eq!(stats.generated.additions, 2);
        assert_eq!(stats.docs.additions, 1);
        assert_eq!(stats.total.additions, 8);
        assert_eq!(stats.files.len(), 5);
        let hot = stats.production_hotspots(3);
        assert_eq!(hot.len(), 1);
        assert_eq!(hot[0].path, "src/main.rs");
    }
}

use crate::diff::{DiffFileHeader, FileKind};
use crate::file_kinds::FileKindRepoConfig;
use crate::risk_rules::{RiskRules, RiskTier};
use crate::status::FileStatus;
use std::collections::BTreeMap;
use std::fmt::Write as _;

const MAX_EXISTING_ROWS: usize = 40;
const MAX_NEW_DIRS: usize = 20;

#[derive(Clone, Copy)]
pub struct RepoRules<'a> {
    pub file_kinds: &'a FileKindRepoConfig,
    pub risk: Option<&'a RiskRules>,
}

impl<'a> RepoRules<'a> {
    pub fn new(file_kinds: &'a FileKindRepoConfig, risk: &'a RiskRules) -> Self {
        Self {
            file_kinds,
            risk: risk.is_declared().then_some(risk),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct OwnedRepoRules {
    pub file_kinds: FileKindRepoConfig,
    pub risk: RiskRules,
}

impl OwnedRepoRules {
    pub fn from_config(
        config: &crate::config::ErConfig,
        key: &str,
        artifact: Option<crate::risk_rules::RiskRuleTable>,
    ) -> Self {
        Self {
            file_kinds: config.file_kinds.repo(key).cloned().unwrap_or_default(),
            risk: config.risk_rules_merged(key, artifact),
        }
    }

    pub fn as_rules(&self) -> RepoRules<'_> {
        RepoRules::new(&self.file_kinds, &self.risk)
    }
}

struct Existing<'h> {
    header: &'h DiffFileHeader,
    tier: String,
    rank: u8,
}

pub fn render_change_facts(headers: &[DiffFileHeader], rules: RepoRules<'_>) -> String {
    let mut new_code: Vec<&DiffFileHeader> = Vec::new();
    let mut existing: Vec<Existing<'_>> = Vec::new();
    let mut other: BTreeMap<&'static str, (usize, usize, usize)> = BTreeMap::new();

    for h in headers {
        let kind = rules.file_kinds.classify(&h.path);
        if kind != FileKind::Production {
            let e = other.entry(kind.as_str()).or_default();
            e.0 += 1;
            e.1 += h.adds;
            e.2 += h.dels;
            continue;
        }
        if is_new(&h.status) {
            new_code.push(h);
        } else {
            let (tier, rank) = risk_of(rules.risk, &h.path);
            existing.push(Existing {
                header: h,
                tier,
                rank,
            });
        }
    }

    let mut out = String::from(
        "# Change facts\n\nComputed by Easy Review from the diff and this repo's config — not an estimate.\n\n",
    );
    let sum = |files: &mut dyn Iterator<Item = &DiffFileHeader>| {
        files.fold((0usize, 0usize, 0usize), |(n, a, d), h| {
            (n + 1, a + h.adds, d + h.dels)
        })
    };
    let (new_n, new_a, _) = sum(&mut new_code.iter().copied());
    let (ex_n, ex_a, ex_d) = sum(&mut existing.iter().map(|e| e.header));
    let deleted = existing
        .iter()
        .filter(|e| e.header.status == FileStatus::Deleted)
        .count();

    let _ = writeln!(out, "## Code (production files only)\n");
    let _ = writeln!(out, "- New files: {new_n} (+{new_a}).");
    let _ = writeln!(
        out,
        "- Existing files edited, renamed or deleted: {ex_n} (+{ex_a} −{ex_d}), {deleted} deleted."
    );
    if other.is_empty() {
        let _ = writeln!(out, "- Non-code files: none.");
    } else {
        let parts: Vec<String> = other
            .iter()
            .map(|(kind, (n, a, d))| format!("{kind} {n} (+{a} −{d})"))
            .collect();
        let _ = writeln!(
            out,
            "- Non-code files, left out above: {}.",
            parts.join(", ")
        );
    }
    let _ = writeln!(
        out,
        "- Risk tiers: {}\n",
        if rules.risk.is_some() {
            "declared for this repo (`[risk]`); tiers below are the declared ones. `ai` means no \
             tier was declared for that path: rate it from what the code does."
        } else {
            "not declared for this repo. Tiers are unknown — do not read `undeclared` as `low`."
        }
    );

    let _ = writeln!(out, "## Existing code this diff touches\n");
    if existing.is_empty() {
        let _ = writeln!(out, "None — every code change is in a new file.\n");
    } else {
        existing.sort_by(|a, b| {
            let churn = |e: &Existing<'_>| e.header.adds + e.header.dels;
            a.rank
                .cmp(&b.rank)
                .then_with(|| churn(b).cmp(&churn(a)))
                .then_with(|| a.header.path.cmp(&b.header.path))
        });
        let _ = writeln!(
            out,
            "| path | change | lines | risk tier |\n|---|---|---|---|"
        );
        for e in existing.iter().take(MAX_EXISTING_ROWS) {
            let _ = writeln!(
                out,
                "| `{}` | {} | +{} −{} | {} |",
                e.header.path,
                status_word(&e.header.status),
                e.header.adds,
                e.header.dels,
                e.tier
            );
        }
        if existing.len() > MAX_EXISTING_ROWS {
            let _ = writeln!(out, "\n…and {} more.", existing.len() - MAX_EXISTING_ROWS);
        }
        out.push('\n');
    }

    let _ = writeln!(out, "## New code, by directory\n");
    if new_code.is_empty() {
        let _ = writeln!(out, "None.");
    } else {
        let mut dirs: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for h in &new_code {
            let dir = h.path.rsplit_once('/').map_or(".", |(d, _)| d);
            let e = dirs.entry(dir).or_default();
            e.0 += 1;
            e.1 += h.adds;
        }
        let mut dirs: Vec<_> = dirs.into_iter().collect();
        dirs.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then_with(|| a.0.cmp(b.0)));
        for (dir, (n, a)) in dirs.iter().take(MAX_NEW_DIRS) {
            let _ = writeln!(out, "- `{dir}/` — {n} files, +{a}");
        }
        if dirs.len() > MAX_NEW_DIRS {
            let _ = writeln!(
                out,
                "- …and {} more directories.",
                dirs.len() - MAX_NEW_DIRS
            );
        }
    }
    out
}

const fn is_new(status: &FileStatus) -> bool {
    matches!(status, FileStatus::Added | FileStatus::Copied(_))
}

const fn status_word(status: &FileStatus) -> &'static str {
    match status {
        FileStatus::Deleted => "deleted",
        FileStatus::Renamed(_) => "renamed",
        FileStatus::Unmerged => "unmerged",
        _ => "edited",
    }
}

fn risk_of(rules: Option<&RiskRules>, path: &str) -> (String, u8) {
    let Some(rules) = rules else {
        return ("undeclared".to_string(), 4);
    };
    let resolved = rules.resolve(path);
    let tier = resolved.tier;
    let label = match resolved.rule {
        Some(_) => tier.as_str().to_string(),
        None => format!("{} (default)", tier.as_str()),
    };
    let rank = match tier {
        RiskTier::High => 0,
        RiskTier::Med => 1,
        RiskTier::Ai => 2,
        RiskTier::Low => 3,
    };
    (label, rank)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn header(path: &str, status: FileStatus, adds: usize, dels: usize) -> DiffFileHeader {
        DiffFileHeader {
            path: path.to_string(),
            status,
            adds,
            dels,
            hunk_count: 1,
            byte_offset: 0,
            byte_length: 0,
            similarity: None,
        }
    }

    fn risk_rules(entries: &[(&str, &str)], default: Option<&str>) -> RiskRules {
        RiskRules {
            project: crate::risk_rules::RiskRuleTable {
                default: default.map(str::to_string),
                rules: entries
                    .iter()
                    .map(|(key, tier)| {
                        ((*key).to_string(), crate::risk_rules::RiskRule::from(*tier))
                    })
                    .collect(),
            },
            user: crate::risk_rules::RiskRuleTable::default(),
        }
    }

    fn no_rules() -> FileKindRepoConfig {
        FileKindRepoConfig::default()
    }

    #[test]
    fn isolated_feature_lists_no_existing_code() {
        let headers = [
            header("src/plates/service.ts", FileStatus::Added, 300, 0),
            header("src/plates/routes.ts", FileStatus::Added, 80, 0),
            header("src/plates/service.test.ts", FileStatus::Added, 200, 0),
        ];
        let kinds = no_rules();
        let facts = render_change_facts(
            &headers,
            RepoRules {
                file_kinds: &kinds,
                risk: None,
            },
        );
        assert!(facts.contains("- New files: 2 (+380)."), "{facts}");
        assert!(!facts.contains("Nothing existing calls into"), "{facts}");
        assert!(
            facts.contains("None — every code change is in a new file."),
            "{facts}"
        );
        assert!(facts.contains("test 1 (+200 −0)"), "{facts}");
        assert!(facts.contains("- `src/plates/` — 2 files, +380"), "{facts}");
    }

    #[test]
    fn edits_and_deletes_are_the_touch_surface() {
        let headers = [
            header("src/plates/service.ts", FileStatus::Added, 300, 0),
            header("src/router.ts", FileStatus::Modified, 2, 0),
            header("src/legacy.ts", FileStatus::Deleted, 0, 40),
        ];
        let kinds = no_rules();
        let facts = render_change_facts(
            &headers,
            RepoRules {
                file_kinds: &kinds,
                risk: None,
            },
        );
        assert!(
            facts.contains("Existing files edited, renamed or deleted: 2 (+2 −40), 1 deleted."),
            "{facts}"
        );
        assert!(
            facts.contains("| `src/router.ts` | edited | +2 −0 | undeclared |"),
            "{facts}"
        );
        assert!(
            facts.contains("| `src/legacy.ts` | deleted | +0 −40 | undeclared |"),
            "{facts}"
        );
        assert!(
            facts.contains("do not read `undeclared` as `low`"),
            "{facts}"
        );
    }

    #[test]
    fn undeclared_differs_from_default_tier() {
        let headers = [
            header("src/router.ts", FileStatus::Modified, 2, 0),
            header("src/util.ts", FileStatus::Modified, 9, 0),
        ];
        let risk = risk_rules(&[("src/router.ts", "high")], None);
        let kinds = no_rules();
        let facts = render_change_facts(
            &headers,
            RepoRules {
                file_kinds: &kinds,
                risk: Some(&risk),
            },
        );
        assert!(
            facts.contains("| `src/router.ts` | edited | +2 −0 | high |"),
            "{facts}"
        );
        assert!(
            facts.contains("| `src/util.ts` | edited | +9 −0 | ai (default) |"),
            "{facts}"
        );
        let router = facts.find("src/router.ts").unwrap();
        let util = facts.find("src/util.ts").unwrap();
        assert!(router < util);
    }

    #[test]
    fn file_kind_overrides_move_lines_out_of_code() {
        let headers = [header("src/api/schema.ts", FileStatus::Modified, 900, 10)];
        let kinds = FileKindRepoConfig::new(BTreeMap::from([(
            "src/api/schema.ts".to_string(),
            "generated".to_string(),
        )]));
        let facts = render_change_facts(
            &headers,
            RepoRules {
                file_kinds: &kinds,
                risk: None,
            },
        );
        assert!(facts.contains("generated 1 (+900 −10)"), "{facts}");
        assert!(
            facts.contains("None — every code change is in a new file."),
            "{facts}"
        );
    }

    #[test]
    fn empty_risk_rules_are_undeclared_on_every_path() {
        let kinds = no_rules();
        let empty = RiskRules::default();
        assert!(RepoRules::new(&kinds, &empty).risk.is_none());

        let mut config = crate::config::ErConfig::default();
        config.risk.items.insert(
            "svc".to_string(),
            crate::risk_rules::RiskRuleTable::default(),
        );
        let owned = OwnedRepoRules::from_config(&config, "svc", None);
        assert!(owned.as_rules().risk.is_none());

        config.user_risk.default = Some("low".to_string());
        let owned = OwnedRepoRules::from_config(&config, "svc", None);
        assert!(owned.as_rules().risk.is_some());
    }

    #[test]
    fn an_unrated_path_ranks_above_a_declared_low_one() {
        let headers = [
            header("src/low.rs", FileStatus::Modified, 90, 0),
            header("src/unrated.rs", FileStatus::Modified, 1, 0),
        ];
        let risk = risk_rules(&[("src/low.rs", "low")], None);
        assert!(risk_of(Some(&risk), "src/unrated.rs").1 < risk_of(Some(&risk), "src/low.rs").1);
        let kinds = no_rules();
        let facts = render_change_facts(
            &headers,
            RepoRules {
                file_kinds: &kinds,
                risk: Some(&risk),
            },
        );
        let unrated = facts.find("| `src/unrated.rs` | edited | +1 −0 | ai (default) |");
        let low = facts.find("| `src/low.rs` | edited | +90 −0 | low |");
        assert!(unrated.is_some() && low.is_some(), "{facts}");
        assert!(unrated < low, "{facts}");
    }

    #[test]
    fn a_copied_file_counts_as_new_code() {
        let headers = [header(
            "src/plates/copy.rs",
            FileStatus::Copied("src/plates/original.rs".to_string()),
            12,
            0,
        )];
        let kinds = no_rules();
        let facts = render_change_facts(
            &headers,
            RepoRules {
                file_kinds: &kinds,
                risk: None,
            },
        );
        assert!(facts.contains("- New files: 1 (+12)."), "{facts}");
        assert!(
            facts.contains("None — every code change is in a new file."),
            "{facts}"
        );
    }
}

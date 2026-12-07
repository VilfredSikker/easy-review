use super::path_rules;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

pub const IMPORTANCE_JSON_BEGIN: &str = "===IMPORTANCE_JSON_BEGIN===";
pub const IMPORTANCE_JSON_END: &str = "===IMPORTANCE_JSON_END===";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskTier {
    High,
    Med,
    Low,
    #[default]
    Ai,
}

impl RiskTier {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "high" => Some(Self::High),
            "med" | "medium" => Some(Self::Med),
            "low" => Some(Self::Low),
            "ai" => Some(Self::Ai),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Med => "med",
            Self::Low => "low",
            Self::Ai => "ai",
        }
    }
}

/// One rule's value: a tier, and optionally the label a reader sees beside it.
///
/// Written as a bare tier (`"db/**" = "high"`) or as an inline table
/// (`"db/**" = { tier = "high", label = "Migrations" }`). The tier stays text
/// until resolution so an unreadable one can be dropped at its level instead of
/// failing the load.
#[derive(Debug, Clone, PartialEq, Eq, JsonSchema)]
pub struct RiskRule {
    pub tier: String,
    pub label: Option<String>,
}

impl RiskRule {
    pub fn tier(&self) -> Option<RiskTier> {
        RiskTier::parse(&self.tier)
    }
}

impl From<&str> for RiskRule {
    fn from(tier: &str) -> Self {
        Self {
            tier: tier.to_string(),
            label: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RiskRuleWire {
    Tier(String),
    Labelled {
        #[serde(default)]
        tier: Option<WireText>,
        #[serde(default)]
        label: Option<WireText>,
    },
    Other(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireText {
    Text(String),
    Other(serde::de::IgnoredAny),
}

impl WireText {
    fn into_text(self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text),
            Self::Other(_) => None,
        }
    }
}

impl<'de> Deserialize<'de> for RiskRule {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match RiskRuleWire::deserialize(deserializer)? {
            RiskRuleWire::Tier(tier) => Self { tier, label: None },
            RiskRuleWire::Labelled { tier, label } => Self {
                tier: tier.and_then(WireText::into_text).unwrap_or_default(),
                label: label.and_then(WireText::into_text),
            },
            RiskRuleWire::Other(_) => Self {
                tier: String::new(),
                label: None,
            },
        })
    }
}

impl Serialize for RiskRule {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match &self.label {
            None => serializer.serialize_str(&self.tier),
            Some(label) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("tier", &self.tier)?;
                map.serialize_entry("label", label)?;
                map.end()
            }
        }
    }
}

/// One source's rule table: keys are paths, globs or file types.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq, JsonSchema)]
#[serde(default)]
pub struct RiskRuleTable {
    /// Tier for a path no rule in either source claims.
    pub default: Option<String>,
    #[serde(flatten)]
    pub rules: BTreeMap<String, RiskRule>,
}

impl RiskRuleTable {
    pub fn is_empty(&self) -> bool {
        self.default.is_none() && self.rules.is_empty()
    }

    pub fn matching_rule(&self, path: &str) -> Option<(&str, &RiskRule, RiskTier)> {
        path_rules::matching_entry(&self.rules, path, RiskRule::tier)
    }

    pub fn default_tier(&self) -> Option<RiskTier> {
        self.default.as_deref().and_then(RiskTier::parse)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RiskConfig {
    #[serde(flatten)]
    pub items: BTreeMap<String, RiskRuleTable>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskRuleSource {
    Project,
    User,
}

impl RiskRuleSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::User => "user",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedRiskRule {
    pub key: String,
    pub label: Option<String>,
    pub source: RiskRuleSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRisk {
    pub tier: RiskTier,
    pub rule: Option<MatchedRiskRule>,
}

#[derive(Debug, Clone, Default)]
pub struct RiskRules {
    pub project: RiskRuleTable,
    pub user: RiskRuleTable,
}

impl RiskRules {
    pub fn is_declared(&self) -> bool {
        !self.project.is_empty() || !self.user.is_empty()
    }

    pub fn matching_rule(&self, path: &str) -> Option<(RiskRuleSource, &str, &RiskRule, RiskTier)> {
        [
            (RiskRuleSource::Project, &self.project),
            (RiskRuleSource::User, &self.user),
        ]
        .into_iter()
        .find_map(|(source, table)| {
            table
                .matching_rule(path)
                .map(|(key, rule, tier)| (source, key, rule, tier))
        })
    }

    pub fn default_tier(&self) -> RiskTier {
        self.project
            .default_tier()
            .or_else(|| self.user.default_tier())
            .unwrap_or_default()
    }

    pub fn tier_of(&self, path: &str) -> RiskTier {
        self.matching_rule(path)
            .map_or_else(|| self.default_tier(), |(_, _, _, tier)| tier)
    }

    pub fn resolve(&self, path: &str) -> ResolvedRisk {
        match self.matching_rule(path) {
            Some((source, key, rule, tier)) => ResolvedRisk {
                tier,
                rule: Some(MatchedRiskRule {
                    key: key.to_string(),
                    label: rule.label.clone(),
                    source,
                }),
            },
            None => ResolvedRisk {
                tier: self.default_tier(),
                rule: None,
            },
        }
    }

    pub fn claim_counts<'p>(
        &self,
        paths: impl IntoIterator<Item = &'p str>,
    ) -> BTreeMap<(RiskRuleSource, String), usize> {
        let mut counts = BTreeMap::new();
        for path in paths {
            if let Some((source, key, _, _)) = self.matching_rule(path) {
                *counts.entry((source, key.to_string())).or_insert(0) += 1;
            }
        }
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::merged_table;

    fn table(entries: &[(&str, &str)], default: Option<&str>) -> RiskRuleTable {
        RiskRuleTable {
            default: default.map(str::to_string),
            rules: entries
                .iter()
                .map(|(k, v)| ((*k).to_string(), RiskRule::from(*v)))
                .collect(),
        }
    }

    fn project(entries: &[(&str, &str)]) -> RiskRules {
        RiskRules {
            project: table(entries, None),
            user: RiskRuleTable::default(),
        }
    }

    #[test]
    fn tiers_read_only_the_current_spellings() {
        for (text, tier) in [
            ("high", RiskTier::High),
            ("MED", RiskTier::Med),
            ("medium", RiskTier::Med),
            (" low ", RiskTier::Low),
            ("ai", RiskTier::Ai),
        ] {
            assert_eq!(RiskTier::parse(text), Some(tier), "{text}");
            assert_eq!(RiskTier::parse(tier.as_str()), Some(tier));
        }
        assert_eq!(RiskTier::parse("critical"), None);
        for old in ["foundational", "isolated", "normal"] {
            assert_eq!(RiskTier::parse(old), None, "{old}");
        }
    }

    #[test]
    fn resolution_takes_the_most_specific_rule_within_a_table() {
        let rules = project(&[
            ("crates/er-service/src/app/filter.rs", "med"),
            ("crates/er-service/src/**", "high"),
            ("*.rs", "low"),
        ]);
        for (path, tier, key) in [
            (
                "crates/er-service/src/app/filter.rs",
                RiskTier::Med,
                Some("crates/er-service/src/app/filter.rs"),
            ),
            (
                "crates/er-service/src/git/mod.rs",
                RiskTier::High,
                Some("crates/er-service/src/**"),
            ),
            ("crates/er-tui/src/main.rs", RiskTier::Low, Some("*.rs")),
            ("desktop-ui/src/lib/types.ts", RiskTier::Ai, None),
        ] {
            let resolved = rules.resolve(path);
            assert_eq!(resolved.tier, tier, "{path}");
            assert_eq!(
                resolved.rule.as_ref().map(|r| r.key.as_str()),
                key,
                "{path}"
            );
            assert_eq!(
                rules.tier_of(path),
                tier,
                "tier_of agrees with resolve: {path}"
            );
        }
    }

    #[test]
    fn the_longest_of_two_matching_globs_wins() {
        let rules = project(&[("crates/**", "low"), ("crates/er-service/**", "high")]);
        assert_eq!(
            rules.tier_of("crates/er-service/src/lib.rs"),
            RiskTier::High
        );
        assert_eq!(rules.tier_of("crates/er-tui/src/main.rs"), RiskTier::Low);
    }

    #[test]
    fn project_rules_come_before_user_rules() {
        let rules = RiskRules {
            project: table(&[("src/**", "high")], None),
            user: table(&[("src/generated/api.rs", "low"), ("*.lock", "low")], None),
        };
        let claimed = rules.resolve("src/generated/api.rs");
        assert_eq!(claimed.tier, RiskTier::High);
        assert_eq!(claimed.rule.unwrap().source, RiskRuleSource::Project);

        let fallback = rules.resolve("Cargo.lock");
        assert_eq!(fallback.tier, RiskTier::Low);
        let rule = fallback.rule.unwrap();
        assert_eq!(
            (rule.source, rule.key.as_str()),
            (RiskRuleSource::User, "*.lock")
        );
    }

    #[test]
    fn a_default_answers_only_when_no_rule_in_either_table_claims_the_path() {
        let rules = RiskRules {
            project: table(&[], Some("med")),
            user: table(&[("*.md", "low")], Some("high")),
        };
        assert_eq!(rules.tier_of("README.md"), RiskTier::Low);
        assert_eq!(
            rules.tier_of("src/lib.rs"),
            RiskTier::Med,
            "project default first"
        );

        let user_default_only = RiskRules {
            project: RiskRuleTable::default(),
            user: table(&[], Some("high")),
        };
        assert_eq!(user_default_only.tier_of("src/lib.rs"), RiskTier::High);
        assert_eq!(RiskRules::default().tier_of("src/lib.rs"), RiskTier::Ai);
    }

    #[test]
    fn an_unreadable_tier_falls_through_without_promoting_a_broader_rule() {
        let rules = RiskRules {
            project: table(&[("src/**", "high"), ("src/a/**", "critical")], None),
            user: table(&[("*.rs", "low")], None),
        };
        let resolved = rules.resolve("src/a/x.rs");
        assert_eq!(resolved.tier, RiskTier::Low);
        assert_eq!(resolved.rule.unwrap().source, RiskRuleSource::User);
    }

    #[test]
    fn claim_counts_name_each_rule_and_skip_idle_ones() {
        let rules = RiskRules {
            project: table(&[("src/**", "high"), ("docs/**", "low")], None),
            user: table(&[("*.lock", "low")], None),
        };
        let counts = rules.claim_counts(["src/a.rs", "src/b.rs", "Cargo.lock", "README.md"]);
        assert_eq!(
            counts.get(&(RiskRuleSource::Project, "src/**".into())),
            Some(&2)
        );
        assert_eq!(
            counts.get(&(RiskRuleSource::User, "*.lock".into())),
            Some(&1)
        );
        assert_eq!(
            counts.get(&(RiskRuleSource::Project, "docs/**".into())),
            None
        );
    }

    #[test]
    fn the_users_config_wins_over_the_artifact() {
        let artifact = table(&[("src/**", "high"), ("db/**", "med")], Some("low"));
        let config = table(&[("src/**", "low")], Some("high"));
        let merged = merged_table(Some(artifact), Some(config));
        assert_eq!(merged.rules["src/**"].tier, "low");
        assert_eq!(merged.rules["db/**"].tier, "med");
        assert_eq!(merged.default.as_deref(), Some("high"));

        let merged = merged_table(Some(table(&[], Some("ai"))), Some(RiskRuleTable::default()));
        assert_eq!(
            merged.default.as_deref(),
            Some("ai"),
            "an unset config default keeps the artifact's"
        );
    }
}

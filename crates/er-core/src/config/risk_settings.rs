use serde::Serialize;

use super::{ErConfig, RiskRuleTable, RiskRules};
use crate::risk_rules::{ResolvedRisk, RiskRuleSource, RiskTier};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskRuleDto {
    pub pattern: String,
    pub tier: String,
    pub readable: bool,
    pub label: Option<String>,
    pub source: RiskRuleSource,
    pub file_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskFileDto {
    pub path: String,
    #[serde(flatten)]
    pub resolved: ResolvedRisk,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskRulesView {
    pub repo: String,
    pub version: u64,
    pub rules: Vec<RiskRuleDto>,
    pub default: RiskTier,
    #[serde(skip)]
    resolver: RiskRules,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskFilesView {
    pub rules: Vec<RiskRuleDto>,
    pub files: Vec<RiskFileDto>,
}

impl RiskRulesView {
    pub fn resolve(&self, paths: &[String]) -> RiskFilesView {
        RiskFilesView {
            rules: risk_rule_rows(&self.resolver, paths),
            files: risk_file_rows(&self.resolver, paths),
        }
    }

    pub fn same_rules(&self, other: &Self) -> bool {
        self.repo == other.repo && self.rules == other.rules && self.default == other.default
    }
}

pub fn risk_rules_view(
    config: &ErConfig,
    repo_key: &str,
    artifact: Option<RiskRuleTable>,
) -> RiskRulesView {
    let resolver = config.risk_rules_merged(repo_key, artifact);
    RiskRulesView {
        repo: repo_key.to_string(),
        version: 0,
        rules: risk_rule_rows(&resolver, &[]),
        default: resolver.default_tier(),
        resolver,
    }
}

pub(super) fn risk_file_rows(rules: &RiskRules, changed_paths: &[String]) -> Vec<RiskFileDto> {
    if !rules.is_declared() {
        return Vec::new();
    }
    changed_paths
        .iter()
        .map(|path| RiskFileDto {
            path: path.clone(),
            resolved: rules.resolve(path),
        })
        .collect()
}

pub(super) fn risk_rule_rows(rules: &RiskRules, changed_paths: &[String]) -> Vec<RiskRuleDto> {
    let counts = rules.claim_counts(changed_paths.iter().map(String::as_str));
    [
        (RiskRuleSource::Project, &rules.project),
        (RiskRuleSource::User, &rules.user),
    ]
    .into_iter()
    .flat_map(|(source, table)| {
        let counts = &counts;
        table.rules.iter().map(move |(pattern, rule)| {
            let tier = rule.tier();
            RiskRuleDto {
                pattern: pattern.clone(),
                tier: tier.map_or_else(|| rule.tier.clone(), |t| t.as_str().to_string()),
                readable: tier.is_some(),
                label: rule.label.clone(),
                source,
                file_count: counts.get(&(source, pattern.clone())).copied().unwrap_or(0),
            }
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::risk_rules;

    #[test]
    fn risk_files_answer_for_the_query_paths() {
        let mut config = ErConfig::default();
        config.risk.items.insert(
            "er".into(),
            risk_rules(&[("src/**", "high")], Some("low")).project,
        );
        let view = risk_rules_view(&config, "er", None);
        assert_eq!(view.rules[0].file_count, 0, "the view counts no files");

        let paths = ["src/a.rs", "docs/b.md"].map(str::to_string);
        let resolved = view.resolve(&paths);

        let tiers: Vec<(&str, RiskTier)> = resolved
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.resolved.tier))
            .collect();
        assert_eq!(
            tiers,
            [("src/a.rs", RiskTier::High), ("docs/b.md", RiskTier::Low)]
        );
        assert!(
            resolved.files[1].resolved.rule.is_none(),
            "the default answers an unclaimed path"
        );
        assert_eq!(resolved.rules[0].file_count, 1);
    }

    #[test]
    fn a_rebuild_with_the_same_rules_is_the_same_view() {
        let mut config = ErConfig::default();
        config
            .risk
            .items
            .insert("er".into(), risk_rules(&[("src/**", "high")], None).project);
        let before = risk_rules_view(&config, "er", None);
        assert!(before.same_rules(&risk_rules_view(&config, "er", None)));
        config.user_risk = risk_rules(&[("*.lock", "low")], None).project;
        assert!(!before.same_rules(&risk_rules_view(&config, "er", None)));
    }

    #[test]
    fn the_view_default_is_the_tier_the_resolver_answers_not_the_text_written() {
        let mut config = ErConfig::default();
        config
            .risk
            .items
            .insert("er".into(), risk_rules(&[], Some("hgih")).project);
        assert_eq!(
            risk_rules_view(&config, "er", None).default,
            RiskTier::default()
        );
        config
            .risk
            .items
            .insert("er".into(), risk_rules(&[], Some("high")).project);
        assert_eq!(risk_rules_view(&config, "er", None).default, RiskTier::High);
    }
}

use crate::artifact::Artifact;
use crate::path_rules;
use crate::risk_rules::{
    RiskRule, RiskRuleSource, RiskRuleTable, RiskTier, IMPORTANCE_JSON_BEGIN, IMPORTANCE_JSON_END,
};
use glob::Pattern;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "The importance job's committed rule table for one repo.\n\nScoped to `repos/<repo>`, so a repository holds one generated table across\nits branches and views. The user's `[risk.<repo>]` entries stay in\n`config.toml` and win over this table for any key they name."
)]
pub struct RiskRulesArtifact {
    #[schemars(
        description = "The repo key this table is for; a load whose key differs treats the\nartifact as absent rather than applying it to the wrong repo."
    )]
    pub repo: String,
    pub table: RiskRuleTable,
}

impl Artifact for RiskRulesArtifact {
    const KIND: &'static str = "risk-rules";
    const VERSION: u32 = 1;
    const FILE: &'static str = "risk-rules.json";
    type Slot = ();
}

pub fn merged_table(
    artifact: Option<RiskRuleTable>,
    config: Option<RiskRuleTable>,
) -> RiskRuleTable {
    let mut merged = artifact.unwrap_or_default();
    if let Some(config) = config {
        if config.default.is_some() {
            merged.default = config.default;
        }
        merged.rules.extend(config.rules);
    }
    merged
}

fn validated(key: &str, rule: RiskRule) -> Option<RiskRule> {
    let tier = rule.tier()?;
    let key = key.trim();
    if key.is_empty() || key == "default" {
        return None;
    }
    if path_rules::is_pattern(key) && Pattern::new(key).is_err() {
        return None;
    }
    Some(RiskRule {
        tier: tier.as_str().to_string(),
        label: rule
            .label
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty()),
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RiskRuleProposal {
    pub repo: String,
    pub default: Option<String>,
    pub rules: BTreeMap<String, RiskRule>,
    pub report: String,
}

impl RiskRuleProposal {
    pub fn from_reply(reply: &str) -> Option<Self> {
        let body = crate::marked_block::last_marked_block(
            reply,
            IMPORTANCE_JSON_BEGIN,
            IMPORTANCE_JSON_END,
        )?;
        serde_json::from_str(body.trim()).ok()
    }

    pub fn into_table(self) -> (RiskRuleTable, usize) {
        let mut dropped = 0;
        let rules = self
            .rules
            .into_iter()
            .filter_map(|(key, rule)| {
                let kept = validated(&key, rule).map(|rule| (key.trim().to_string(), rule));
                dropped += usize::from(kept.is_none());
                kept
            })
            .collect();
        let default = self.default.and_then(|d| match RiskTier::parse(&d) {
            Some(tier) => Some(tier.as_str().to_string()),
            None => {
                dropped += 1;
                None
            }
        });
        (RiskRuleTable { default, rules }, dropped)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskRuleEdit {
    pub source: RiskRuleSource,
    #[serde(default)]
    pub repo: String,
    pub pattern: String,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub replaces: Option<String>,
}

pub fn apply_risk_rule_edit(
    config: &mut super::ErConfig,
    edit: RiskRuleEdit,
) -> Result<(), String> {
    let new_rule = match &edit.tier {
        Some(tier) => Some(
            validated(
                &edit.pattern,
                RiskRule {
                    tier: tier.clone(),
                    label: edit.label.clone(),
                },
            )
            .ok_or_else(|| {
                format!(
                    "`{}` = `{tier}` is not a usable rule: the tier must be high, med, low or ai, \
                     and a pattern must compile",
                    edit.pattern
                )
            })?,
        ),
        None => None,
    };
    let table = match edit.source {
        RiskRuleSource::User => &mut config.user_risk,
        RiskRuleSource::Project => {
            let repo = edit.repo.trim();
            if repo.is_empty() {
                return Err("a project rule needs the repo it belongs to".into());
            }
            config.risk.items.entry(repo.to_string()).or_default()
        }
    };
    if let Some(old) = edit.replaces.as_deref() {
        table.rules.remove(old);
    }
    let key = edit.pattern.trim().to_string();
    match new_rule {
        Some(rule) => {
            table.rules.insert(key, rule);
        }
        None => {
            table.rules.remove(&key);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ErConfig;

    fn marked(json: &str) -> String {
        format!(
            "Here is the table.\n{}\n{json}\n{}\n",
            IMPORTANCE_JSON_BEGIN, IMPORTANCE_JSON_END
        )
    }

    #[test]
    fn a_proposal_is_read_out_of_the_reply_with_labels() {
        let reply = marked(
            r#"{"repo":"er","default":"ai","rules":{"src/auth/**":{"tier":"high","label":"Auth"},"*.md":"low"},"report":"6 rules"}"#,
        );
        let proposal = RiskRuleProposal::from_reply(&reply).expect("proposal");
        assert_eq!(proposal.repo, "er");
        assert_eq!(proposal.report, "6 rules");
        assert_eq!(proposal.rules["src/auth/**"].label.as_deref(), Some("Auth"));
        assert_eq!(proposal.rules["*.md"].tier, "low");
    }

    #[test]
    fn a_reply_without_a_marked_table_proposes_nothing() {
        assert!(RiskRuleProposal::from_reply("I could not read the tree.").is_none());
    }

    #[test]
    fn unusable_rules_are_dropped_counted_and_the_rest_canonicalized() {
        let proposal = RiskRuleProposal {
            repo: "er".into(),
            default: Some("banana".into()),
            rules: BTreeMap::from([
                ("src/**".to_string(), RiskRule::from("HIGH")),
                ("docs/**".to_string(), RiskRule::from("LOW")),
                ("weird/**".to_string(), RiskRule::from("nonsense")),
                ("crates/[".to_string(), RiskRule::from("high")),
            ]),
            report: String::new(),
        };
        let (table, dropped) = proposal.into_table();
        assert_eq!(dropped, 3, "bad tier, bad pattern and bad default");
        assert_eq!(table.default, None);
        assert_eq!(
            table.rules["src/**"].tier, "high",
            "written in today's spelling"
        );
        assert_eq!(table.rules["docs/**"].tier, "low");
        assert_eq!(table.rules.len(), 2);
    }

    fn edit(source: RiskRuleSource, pattern: &str, tier: Option<&str>) -> RiskRuleEdit {
        RiskRuleEdit {
            source,
            repo: "er".into(),
            pattern: pattern.into(),
            tier: tier.map(str::to_string),
            label: None,
            replaces: None,
        }
    }

    #[test]
    fn an_edit_sets_renames_and_removes_a_rule() {
        let mut config = ErConfig::default();
        let mut set = edit(RiskRuleSource::Project, "db/**", Some("HIGH"));
        set.label = Some(" Migrations ".into());
        apply_risk_rule_edit(&mut config, set).unwrap();
        assert_eq!(
            config.risk.items["er"].rules["db/**"],
            RiskRule {
                tier: "high".into(),
                label: Some("Migrations".into())
            }
        );

        let mut rename = edit(RiskRuleSource::Project, "db/migrations/**", Some("high"));
        rename.replaces = Some("db/**".into());
        apply_risk_rule_edit(&mut config, rename).unwrap();
        assert_eq!(
            config.risk.items["er"].rules.keys().collect::<Vec<_>>(),
            vec!["db/migrations/**"]
        );

        apply_risk_rule_edit(
            &mut config,
            edit(RiskRuleSource::Project, "db/migrations/**", None),
        )
        .unwrap();
        assert!(config.risk.items["er"].rules.is_empty());
    }

    #[test]
    fn a_user_edit_lands_in_the_table_every_repo_reads() {
        let mut config = ErConfig::default();
        apply_risk_rule_edit(
            &mut config,
            edit(RiskRuleSource::User, "*.lock", Some("low")),
        )
        .unwrap();
        assert!(config.risk.items.is_empty());
        assert_eq!(
            config.risk_rules("anything").tier_of("Cargo.lock"),
            RiskTier::Low
        );
    }

    #[test]
    fn an_unusable_edit_is_refused_and_changes_nothing() {
        let mut config = ErConfig::default();
        for bad in [
            edit(RiskRuleSource::Project, "src/**", Some("critical")),
            edit(RiskRuleSource::Project, "src/[", Some("high")),
            edit(RiskRuleSource::Project, "default", Some("high")),
            edit(RiskRuleSource::Project, "  ", Some("high")),
            RiskRuleEdit {
                repo: String::new(),
                ..edit(RiskRuleSource::Project, "src/**", Some("high"))
            },
        ] {
            assert!(apply_risk_rule_edit(&mut config, bad).is_err());
        }
        assert!(config.risk.items.is_empty());
        assert!(config.user_risk.is_empty());
    }
}

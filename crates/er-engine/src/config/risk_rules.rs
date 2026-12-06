pub use er_core::config::{
    apply_risk_rule_edit, merged_table, RiskRuleEdit, RiskRuleProposal, RiskRulesArtifact,
};
pub use er_core::risk_rules::{
    MatchedRiskRule, ResolvedRisk, RiskConfig, RiskRule, RiskRuleSource, RiskRuleTable, RiskRules,
    RiskTier, IMPORTANCE_JSON_BEGIN, IMPORTANCE_JSON_END,
};
pub use er_store::kinds::risk_rules::{load_risk_rules_table, CommitRiskRuleProposal};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ErConfig;
    use std::collections::BTreeMap;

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
            ("crates/er-engine/src/app/filter.rs", "med"),
            ("crates/er-engine/src/**", "high"),
            ("*.rs", "low"),
        ]);
        for (path, tier, key) in [
            (
                "crates/er-engine/src/app/filter.rs",
                RiskTier::Med,
                Some("crates/er-engine/src/app/filter.rs"),
            ),
            (
                "crates/er-engine/src/git/mod.rs",
                RiskTier::High,
                Some("crates/er-engine/src/**"),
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
        let rules = project(&[("crates/**", "low"), ("crates/er-engine/**", "high")]);
        assert_eq!(rules.tier_of("crates/er-engine/src/lib.rs"), RiskTier::High);
        assert_eq!(rules.tier_of("crates/er-tui/src/main.rs"), RiskTier::Low);
    }

    /// The project table is written about this repo; the user's applies to
    /// every repo. So the project answers first, however broad its rule.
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

    /// A default is weaker than any rule: a project default must not hide a
    /// user rule, or setting one would silently switch off every user rule.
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

    /// A typo in the winning rule resolves to nothing at its level, never to
    /// the next-shortest key: path_rules' fall-through, kept across tables.
    #[test]
    fn an_unreadable_tier_falls_through_without_promoting_a_broader_rule() {
        let rules = RiskRules {
            project: table(&[("src/**", "high"), ("src/a/**", "critical")], None),
            user: table(&[("*.rs", "low")], None),
        };
        // The glob level's winner does not read, so the file-type level and
        // then the user table answer.
        let resolved = rules.resolve("src/a/x.rs");
        assert_eq!(resolved.tier, RiskTier::Low);
        assert_eq!(resolved.rule.unwrap().source, RiskRuleSource::User);
    }

    #[test]
    fn a_table_reads_bare_tiers_labelled_rules_and_a_default() {
        let config: ErConfig = toml::from_str(
            r#"
            [risk.easy-review]
            default = "low"
            "db/migrations/**" = { tier = "high", label = "Migrations" }
            "*.md" = "low"

            [user_risk]
            "*.lock" = { tier = "low" }
            "#,
        )
        .unwrap();
        let rules = config.risk_rules("easy-review");
        assert_eq!(rules.project.rules.len(), 2, "`default` is not a rule");
        let resolved = rules.resolve("db/migrations/0001.sql");
        assert_eq!(resolved.tier, RiskTier::High);
        assert_eq!(resolved.rule.unwrap().label.as_deref(), Some("Migrations"));
        assert_eq!(rules.tier_of("src/lib.rs"), RiskTier::Low);
        assert_eq!(rules.tier_of("Cargo.lock"), RiskTier::Low);

        let other = config.risk_rules("other");
        assert!(other.project.is_empty());
        assert_eq!(other.tier_of("Cargo.lock"), RiskTier::Low);
        assert_eq!(other.tier_of("README.md"), RiskTier::Ai);
    }

    #[test]
    fn a_table_round_trips_through_toml_with_bare_tiers_kept_bare() {
        let mut config = ErConfig::default();
        config.risk.items.insert(
            "er".into(),
            RiskRuleTable {
                default: None,
                rules: BTreeMap::from([
                    ("*.md".to_string(), RiskRule::from("low")),
                    (
                        "db/**".to_string(),
                        RiskRule {
                            tier: "high".into(),
                            label: Some("Migrations".into()),
                        },
                    ),
                ]),
            },
        );
        let text = toml::to_string_pretty(&config).unwrap();
        assert!(text.contains(r#""*.md" = "low""#), "{text}");
        let back: ErConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.risk.items["er"], config.risk.items["er"]);
    }

    /// An empty `[user_risk]` table is not written back as an empty section:
    /// the file is the user's, and noise in it is not free.
    #[test]
    fn empty_rule_sections_are_not_written() {
        let text = toml::to_string_pretty(&ErConfig::default()).unwrap();
        assert!(!text.contains("user_risk"), "{text}");
    }

    #[test]
    fn an_importance_table_is_ignored() {
        let config: ErConfig = toml::from_str(
            r#"
            [importance.easy-review]
            "src/**" = "foundational"
            "#,
        )
        .expect("an old table does not fail the load");
        assert!(!config.risk_rules("easy-review").is_declared());
        assert_eq!(
            config.risk_rules("easy-review").tier_of("src/lib.rs"),
            RiskTier::Ai
        );
    }

    /// A malformed rule value must not fail the parse: a failed parse loads the
    /// defaults, and the next save writes them over every other section.
    #[test]
    fn a_malformed_rule_is_unreadable_and_the_rest_of_the_config_loads() {
        let config: ErConfig = toml::from_str(
            r#"
            [features]
            view_branch = false
            [risk.er]
            "db/**" = { teir = "high" }
            "src/**" = { tier = "high", label = 7 }
            "lib/**" = 3
            "docs/**" = "low"
            "#,
        )
        .expect("a malformed rule does not fail the load");
        assert!(!config.features.view_branch, "other sections survive");

        let rules = config.risk_rules("er");
        assert_eq!(rules.project.rules["db/**"].tier(), None);
        assert_eq!(rules.project.rules["lib/**"].tier(), None);
        assert_eq!(rules.tier_of("db/0001.sql"), RiskTier::Ai);
        assert_eq!(rules.resolve("db/0001.sql").rule, None, "claims nothing");
        assert_eq!(rules.tier_of("lib/x.rs"), RiskTier::Ai);
        let src = &rules.project.rules["src/**"];
        assert_eq!(
            (src.tier(), src.label.as_deref()),
            (Some(RiskTier::High), None)
        );
        assert_eq!(rules.tier_of("docs/a.md"), RiskTier::Low);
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

    /// The user's config wins for a key it names, and its default wins when it
    /// set one; the artifact fills the gaps.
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

use er_core::config::{RiskRuleProposal, RiskRulesArtifact};
use er_core::risk_rules::RiskRuleTable;

use crate::{ArtifactKey, ArtifactStore, Loaded, Scope, Slug};

pub fn load_risk_rules_artifact(repo: &str, store: &ArtifactStore) -> Option<RiskRulesArtifact> {
    let scope = Scope::Repo {
        repo: Slug::new(repo).ok()?,
    };
    let key = ArtifactKey::<RiskRulesArtifact>::new(scope, ()).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) if stored.value.repo == repo => Some(stored.value),
        _ => None,
    }
}

pub fn load_risk_rules_table(repo: &str) -> Option<RiskRuleTable> {
    load_risk_rules_artifact(repo, &crate::layout::store()).map(|artifact| artifact.table)
}

pub fn restore_risk_rules(
    repo: &str,
    store: &ArtifactStore,
    artifact: Option<RiskRulesArtifact>,
) -> anyhow::Result<()> {
    let scope = Scope::Repo {
        repo: Slug::new(repo)?,
    };
    let key = ArtifactKey::<RiskRulesArtifact>::new(scope, ())?;
    match artifact {
        Some(artifact) if artifact.repo != repo => {
            anyhow::bail!("risk rules for `{}` are not `{repo}`'s", artifact.repo)
        }
        Some(artifact) => store.write_durable(&key, &artifact)?,
        None => store.delete(&key)?,
    }
    Ok(())
}

pub trait CommitRiskRuleProposal {
    fn commit_to_store(self, repo: &str, store: &ArtifactStore) -> anyhow::Result<(usize, usize)>;
}

impl CommitRiskRuleProposal for RiskRuleProposal {
    fn commit_to_store(self, repo: &str, store: &ArtifactStore) -> anyhow::Result<(usize, usize)> {
        if self.repo != repo {
            anyhow::bail!("risk rule proposal names `{}`, not `{repo}`", self.repo);
        }
        let (table, dropped) = self.into_table();
        let kept = table.rules.len();
        let artifact = RiskRulesArtifact {
            repo: repo.to_string(),
            table,
        };
        let scope = Scope::Repo {
            repo: Slug::new(repo)?,
        };
        let key = ArtifactKey::<RiskRulesArtifact>::new(scope, ())?;
        store.write_durable(&key, &artifact)?;
        Ok((kept, dropped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::risk_rules::RiskRule;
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

    #[test]
    fn a_proposal_naming_another_repo_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(tmp.path());
        let proposal = RiskRuleProposal {
            repo: "someone-elses".into(),
            ..Default::default()
        };
        let err = proposal.commit_to_store("er", &store).unwrap_err();
        assert!(err.to_string().contains("someone-elses"), "{err}");
    }
    #[test]
    fn committing_a_proposal_writes_the_artifact_and_never_the_config() {
        let tmp = tempfile::tempdir().unwrap();
        let config_path = tmp.path().join("config.toml");
        let store = ArtifactStore::new(tmp.path().join("store"));

        crate::config_home::with_managed_config_path(&config_path, || {
            let proposal = RiskRuleProposal {
                repo: "er".into(),
                default: None,
                rules: BTreeMap::from([("src/**".to_string(), RiskRule::from("high"))]),
                report: "1 rule".into(),
            };
            let (kept, dropped) = proposal.commit_to_store("er", &store).unwrap();
            assert_eq!((kept, dropped), (1, 0));
            assert!(
                !config_path.exists(),
                "the job must not write the config file"
            );

            let key = ArtifactKey::<RiskRulesArtifact>::new(
                Scope::Repo {
                    repo: Slug::new("er").unwrap(),
                },
                (),
            )
            .unwrap();
            assert!(store.path(&key).is_file(), "the artifact was not committed");
            let loaded = load_risk_rules_artifact("er", &store).expect("the artifact reads back");
            assert_eq!(loaded.repo, "er");
            assert_eq!(loaded.table.rules["src/**"].tier, "high");
        });
    }
    #[test]
    fn a_mismatched_artifact_reads_as_absent() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(tmp.path());
        let artifact = RiskRulesArtifact {
            repo: "other".into(),
            table: table(&[("src/**", "high")], None),
        };
        let key = ArtifactKey::<RiskRulesArtifact>::new(
            Scope::Repo {
                repo: Slug::new("er").unwrap(),
            },
            (),
        )
        .unwrap();
        store.write_durable(&key, &artifact).unwrap();
        assert!(load_risk_rules_artifact("er", &store).is_none());
    }
}

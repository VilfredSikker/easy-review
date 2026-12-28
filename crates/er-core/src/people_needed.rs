use crate::path_rules;
use crate::review::RiskLevel;
use crate::triage::{ReachLevel, TriageReview};
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PeopleNeeded {
    #[serde(rename = "none")]
    NoPerson,
    #[serde(rename = "one")]
    OnePerson,
    #[serde(rename = "two")]
    TwoPeople,
}

impl PeopleNeeded {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoPerson => "none",
            Self::OnePerson => "one",
            Self::TwoPeople => "two",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NoPerson => "no person",
            Self::OnePerson => "1 person",
            Self::TwoPeople => "2 people",
        }
    }

    fn from_rule(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("two") {
            Self::TwoPeople
        } else {
            Self::OnePerson
        }
    }

    const fn step_up(self) -> Self {
        match self {
            Self::NoPerson => Self::OnePerson,
            Self::OnePerson | Self::TwoPeople => Self::TwoPeople,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeopleNeededLabel {
    pub level: Option<PeopleNeeded>,
    pub reasons: Vec<String>,
    pub paths_checked: bool,
    pub fresh: bool,
}

impl PeopleNeededLabel {
    pub fn level_str(&self) -> &'static str {
        self.level.map_or("unknown", PeopleNeeded::as_str)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PeopleNeededRepoConfig {
    pub trusted_authors: Vec<String>,
    pub always_human: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PeopleNeededConfig {
    pub repos: BTreeMap<String, PeopleNeededRepoConfig>,
}

impl PeopleNeededConfig {
    pub fn is_empty(&self) -> bool {
        self.repos.is_empty()
    }

    pub fn repo(&self, repo: &str) -> Option<&PeopleNeededRepoConfig> {
        self.repos.get(repo)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireText {
    Text(String),
    Other(IgnoredAny),
}

impl WireText {
    fn into_text(self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text),
            Self::Other(_) => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireList {
    List(Vec<WireText>),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireMap<V> {
    Map(BTreeMap<String, V>),
    Other(IgnoredAny),
}

impl<V> WireMap<V> {
    fn into_map(self) -> BTreeMap<String, V> {
        match self {
            Self::Map(map) => map,
            Self::Other(_) => BTreeMap::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireRepo {
    Table {
        #[serde(default)]
        trusted_authors: Option<WireList>,
        #[serde(default)]
        always_human: Option<WireMap<WireText>>,
    },
    Other(IgnoredAny),
}

impl<'de> Deserialize<'de> for PeopleNeededRepoConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let WireRepo::Table {
            trusted_authors,
            always_human,
        } = WireRepo::deserialize(deserializer)?
        else {
            return Ok(Self::default());
        };
        let trusted_authors = match trusted_authors {
            Some(WireList::List(items)) => {
                items.into_iter().filter_map(WireText::into_text).collect()
            }
            Some(WireList::Other(_)) | None => Vec::new(),
        };
        let always_human = always_human
            .map(WireMap::into_map)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(glob, value)| value.into_text().map(|value| (glob, value)))
            .collect();
        Ok(Self {
            trusted_authors,
            always_human,
        })
    }
}

impl<'de> Deserialize<'de> for PeopleNeededConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self {
            repos: WireMap::<PeopleNeededRepoConfig>::deserialize(deserializer)?.into_map(),
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PeopleNeededInputs<'a> {
    pub fresh: bool,
    pub changed_paths: Option<&'a [String]>,
    pub author: Option<&'a str>,
    pub rules: Option<&'a PeopleNeededRepoConfig>,
}

pub fn people_needed(
    triage: Option<&TriageReview>,
    inputs: &PeopleNeededInputs<'_>,
) -> Option<PeopleNeededLabel> {
    triage.map(|triage| people_needed_for(triage, inputs))
}

pub fn people_needed_for(
    triage: &TriageReview,
    inputs: &PeopleNeededInputs<'_>,
) -> PeopleNeededLabel {
    let mut reasons = Vec::new();
    let mut level = base_level(triage, &mut reasons);

    if triage.sensitive.is_flagged() {
        let kind = triage
            .sensitive
            .reasons
            .iter()
            .filter(|reason| !reason.evidence.trim().is_empty())
            .map(|reason| reason.kind.trim())
            .find(|kind| !kind.is_empty())
            .unwrap_or("evidence cited");
        raise_to(
            &mut level,
            PeopleNeeded::OnePerson,
            format!("sensitive: {kind}"),
            &mut reasons,
        );
    }

    let always_human = inputs
        .rules
        .map(|rules| &rules.always_human)
        .filter(|rules| !rules.is_empty());
    let paths_checked = always_human.is_none() || inputs.changed_paths.is_some();
    if let (Some(rules), Some(paths)) = (always_human, inputs.changed_paths) {
        let strongest = paths
            .iter()
            .flat_map(|path| {
                path_rules::matching_entries(rules, path)
                    .into_iter()
                    .map(move |(glob, value)| (path, glob, PeopleNeeded::from_rule(value)))
            })
            .max_by_key(|(_, _, need)| *need);
        if let Some((path, glob, need)) = strongest {
            raise_to(
                &mut level,
                need,
                format!("{path} matches {glob}"),
                &mut reasons,
            );
        }
    }

    if !paths_checked && level == Some(PeopleNeeded::NoPerson) {
        level = Some(PeopleNeeded::OnePerson);
        reasons.push("changed paths not checked".to_string());
    }

    if let Some(current) = level {
        match trust(inputs.author, inputs.rules) {
            Trust::Trusted => {}
            Trust::NoList => raise_to(
                &mut level,
                PeopleNeeded::OnePerson,
                "no trusted-author list".to_string(),
                &mut reasons,
            ),
            Trust::Untrusted(why) => {
                let up = current.step_up();
                if up != current {
                    level = Some(up);
                    reasons.push(why);
                }
            }
        }
    }

    PeopleNeededLabel {
        level,
        reasons,
        paths_checked,
        fresh: inputs.fresh,
    }
}

fn base_level(triage: &TriageReview, reasons: &mut Vec<String>) -> Option<PeopleNeeded> {
    let risk = triage.diff_stats.approx_risk;
    let reach = triage.reach.level;
    let (level, reason) = match risk {
        RiskLevel::High => (Some(PeopleNeeded::TwoPeople), "high risk".to_string()),
        RiskLevel::Medium => (Some(PeopleNeeded::OnePerson), "medium risk".to_string()),
        RiskLevel::Low => {
            let level = match reach {
                ReachLevel::Isolated | ReachLevel::Contained => PeopleNeeded::NoPerson,
                ReachLevel::Broad | ReachLevel::Unknown => PeopleNeeded::OnePerson,
            };
            (Some(level), format!("low risk, {} reach", reach.as_str()))
        }
        RiskLevel::Info => (None, "triage gave no risk".to_string()),
    };
    reasons.push(reason);
    level
}

fn raise_to(
    level: &mut Option<PeopleNeeded>,
    floor: PeopleNeeded,
    reason: String,
    reasons: &mut Vec<String>,
) {
    if level.is_none_or(|current| current < floor) {
        *level = Some(floor);
        reasons.push(reason);
    }
}

enum Trust {
    Trusted,
    NoList,
    Untrusted(String),
}

fn trust(author: Option<&str>, rules: Option<&PeopleNeededRepoConfig>) -> Trust {
    let trusted = rules
        .map(|rules| rules.trusted_authors.as_slice())
        .filter(|list| !list.is_empty());
    let Some(trusted) = trusted else {
        return Trust::NoList;
    };
    let Some(author) = author.map(str::trim).filter(|a| !a.is_empty()) else {
        return Trust::Untrusted("author unknown".to_string());
    };
    if trusted
        .iter()
        .any(|name| name.trim().eq_ignore_ascii_case(author))
    {
        Trust::Trusted
    } else {
        Trust::Untrusted(format!("{author} is not a trusted author"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triage(risk: &str, reach: &str, sensitive: &[(&str, &str)]) -> TriageReview {
        let sensitive: Vec<_> = sensitive
            .iter()
            .map(|(kind, evidence)| serde_json::json!({"kind": kind, "evidence": evidence}))
            .collect();
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "diff_hash": "h",
            "diff_stats": {"approx_risk": risk},
            "reach": {"level": reach},
            "sensitive": {"reasons": sensitive},
        }))
        .unwrap()
    }

    fn rules(trusted: &[&str], always_human: &[(&str, &str)]) -> PeopleNeededRepoConfig {
        PeopleNeededRepoConfig {
            trusted_authors: trusted.iter().map(|s| (*s).to_string()).collect(),
            always_human: always_human
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        }
    }

    struct Row {
        name: &'static str,
        triage: Option<TriageReview>,
        paths: Option<Vec<String>>,
        author: Option<&'static str>,
        rules: Option<PeopleNeededRepoConfig>,
        expect: Option<&'static str>,
    }

    fn row(name: &'static str, triage: TriageReview, expect: &'static str) -> Row {
        Row {
            name,
            triage: Some(triage),
            paths: Some(vec!["src/app.rs".to_string()]),
            author: Some("alice"),
            rules: Some(rules(&["alice"], &[])),
            expect: Some(expect),
        }
    }

    fn label_of(row: &Row) -> Option<PeopleNeededLabel> {
        people_needed(
            row.triage.as_ref(),
            &PeopleNeededInputs {
                fresh: true,
                changed_paths: row.paths.as_deref(),
                author: row.author,
                rules: row.rules.as_ref(),
            },
        )
    }

    #[test]
    fn people_needed_follows_the_decision_table() {
        let db_two = rules(&["alice"], &[("db/**", "two"), ("auth/**", "tow")]);
        let rows = vec![
            Row {
                triage: None,
                expect: None,
                ..row("no triage gives no label", triage("high", "broad", &[]), "")
            },
            row("high risk is two", triage("high", "isolated", &[]), "two"),
            row(
                "medium risk is one",
                triage("medium", "isolated", &[]),
                "one",
            ),
            row(
                "low isolated is none",
                triage("low", "isolated", &[]),
                "none",
            ),
            row(
                "low contained is none",
                triage("low", "contained", &[]),
                "none",
            ),
            row("low broad is one", triage("low", "broad", &[]), "one"),
            row(
                "low unknown reach is one",
                triage("low", "unknown", &[]),
                "one",
            ),
            row(
                "info is unknown",
                triage("info", "isolated", &[]),
                "unknown",
            ),
            row(
                "sensitive evidence is at least one",
                triage("low", "isolated", &[("authentication", "src/auth.rs:4")]),
                "one",
            ),
            row(
                "sensitive evidence lifts unknown",
                triage("info", "isolated", &[("secret", "src/keys.rs:1")]),
                "one",
            ),
            row(
                "sensitive without evidence does not count",
                triage("low", "isolated", &[("authentication", "  ")]),
                "none",
            ),
            Row {
                paths: Some(vec!["src/a.rs".into(), "db/migrate.sql".into()]),
                rules: Some(db_two.clone()),
                ..row("always_human two", triage("low", "isolated", &[]), "two")
            },
            Row {
                paths: Some(vec!["auth/login.rs".into()]),
                rules: Some(db_two.clone()),
                ..row("the typo tow is one", triage("low", "isolated", &[]), "one")
            },
            Row {
                paths: Some(vec!["src/a.rs".into()]),
                rules: Some(db_two.clone()),
                ..row("no rule matches", triage("low", "isolated", &[]), "none")
            },
            Row {
                paths: None,
                rules: Some(db_two.clone()),
                ..row(
                    "unchecked paths are one",
                    triage("low", "isolated", &[]),
                    "one",
                )
            },
            Row {
                paths: None,
                ..row(
                    "no rules leaves nothing to check",
                    triage("low", "isolated", &[]),
                    "none",
                )
            },
            Row {
                rules: None,
                ..row(
                    "no trust list floors low isolated at one",
                    triage("low", "isolated", &[]),
                    "one",
                )
            },
            Row {
                rules: None,
                ..row(
                    "no trust list floors low contained at one",
                    triage("low", "contained", &[]),
                    "one",
                )
            },
            Row {
                rules: None,
                ..row(
                    "no trust list leaves low broad at one",
                    triage("low", "broad", &[]),
                    "one",
                )
            },
            Row {
                rules: None,
                ..row(
                    "no trust list leaves low unknown reach at one",
                    triage("low", "unknown", &[]),
                    "one",
                )
            },
            Row {
                rules: None,
                ..row(
                    "no trust list leaves medium at one",
                    triage("medium", "isolated", &[]),
                    "one",
                )
            },
            Row {
                rules: None,
                ..row("two stays two", triage("high", "isolated", &[]), "two")
            },
            Row {
                rules: None,
                ..row(
                    "unknown stays unknown without a trust list",
                    triage("info", "isolated", &[]),
                    "unknown",
                )
            },
            Row {
                paths: Some(vec!["db/x.sql".into()]),
                rules: Some(rules(&["alice"], &[("*.sql", "two"), ("db/**", "one")])),
                ..row(
                    "overlapping rules across tiers take the strongest",
                    triage("low", "isolated", &[]),
                    "two",
                )
            },
            Row {
                paths: Some(vec!["db/seeds/x.sql".into()]),
                rules: Some(rules(
                    &["alice"],
                    &[("db/**", "two"), ("db/seeds/**", "one")],
                )),
                ..row(
                    "overlapping globs take the strongest",
                    triage("low", "isolated", &[]),
                    "two",
                )
            },
            Row {
                author: None,
                ..row(
                    "an unknown author steps up",
                    triage("low", "isolated", &[]),
                    "one",
                )
            },
            Row {
                author: Some("mallory"),
                ..row(
                    "an untrusted author steps up",
                    triage("low", "contained", &[]),
                    "one",
                )
            },
            Row {
                author: Some("ALICE"),
                ..row(
                    "trust ignores case",
                    triage("low", "contained", &[]),
                    "none",
                )
            },
        ];
        for row in &rows {
            let label = label_of(row);
            assert_eq!(
                label.as_ref().map(PeopleNeededLabel::level_str),
                row.expect,
                "{}",
                row.name
            );
        }
    }

    #[test]
    fn reasons_name_the_base_first_and_each_raise() {
        let r = Row {
            rules: None,
            ..row(
                "",
                triage("low", "isolated", &[("authentication", "src/auth.rs:4")]),
                "",
            )
        };
        let label = label_of(&r).unwrap();
        assert_eq!(
            label.reasons,
            ["low risk, isolated reach", "sensitive: authentication",]
        );
        assert!(label.paths_checked);
        assert_eq!(label.level, Some(PeopleNeeded::OnePerson));
    }

    #[test]
    fn unchecked_paths_are_reported() {
        let r = Row {
            paths: None,
            rules: Some(rules(&["alice"], &[("db/**", "two")])),
            ..row("", triage("low", "isolated", &[]), "")
        };
        let label = label_of(&r).unwrap();
        assert!(!label.paths_checked);
        assert_eq!(label.reasons.last().unwrap(), "changed paths not checked");
    }

    #[test]
    fn people_needed_wrong_types_cost_only_that_entry() {
        let config: PeopleNeededConfig = serde_json::from_value(serde_json::json!({
            "acme/app": {
                "trusted_authors": ["alice", 3, "bob"],
                "always_human": {"db/**": "two", "keys/**": 2, "auth/**": "one"},
                "unknown_key": true,
            },
            "acme/typo": "not a table",
            "acme/wrong": {"trusted_authors": "alice", "always_human": ["db/**"]},
        }))
        .unwrap();
        assert_eq!(
            config.repos["acme/app"],
            rules(&["alice", "bob"], &[("db/**", "two"), ("auth/**", "one")])
        );
        assert_eq!(config.repos["acme/typo"], PeopleNeededRepoConfig::default());
        assert_eq!(
            config.repos["acme/wrong"],
            PeopleNeededRepoConfig::default()
        );

        let whole: PeopleNeededConfig = serde_json::from_value(serde_json::json!(7)).unwrap();
        assert_eq!(whole, PeopleNeededConfig::default());
    }
}

use std::path::Path;

use er_core::risk_rules::RiskTier;
use toml::{Table, Value};

const SHOWN: usize = 3;

pub(super) fn unread_notice(path: &Path, table: &Table) -> Option<String> {
    let unread = unread_entries(table);
    if unread.is_empty() {
        return None;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let mut list = unread
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if unread.len() > SHOWN {
        list.push_str(&format!(" and {} more", unread.len() - SHOWN));
    }
    Some(format!(
        "{name} has values that could not be read and are ignored: {list}. Quit, fix the file, then start again."
    ))
}

pub(super) fn unread_entries(table: &Table) -> Vec<String> {
    let mut unread = Vec::new();
    if let Some(section) = table.get("people_needed") {
        people_needed(section, &mut unread);
    }
    for name in ["risk", "user_risk"] {
        let Some(Value::Table(items)) = table.get(name) else {
            continue;
        };
        for (item, rules) in items {
            let Value::Table(rules) = rules else {
                continue;
            };
            for (key, rule) in rules {
                let reads = if key == "default" {
                    rule.as_str().is_some_and(is_tier)
                } else {
                    risk_rule_reads(rule)
                };
                if !reads {
                    unread.push(entry(&[name, item, key]));
                }
            }
        }
    }
    unread
}

fn people_needed(section: &Value, unread: &mut Vec<String>) {
    let Value::Table(repos) = section else {
        unread.push("people_needed".to_string());
        return;
    };
    for (repo, rules) in repos {
        let Value::Table(rules) = rules else {
            unread.push(entry(&["people_needed", repo]));
            continue;
        };
        for (key, value) in rules {
            match (key.as_str(), value) {
                ("trusted_authors", Value::Array(authors)) if all_text(authors) => {}
                ("always_human", Value::Table(globs)) => unread.extend(
                    globs
                        .iter()
                        .filter(|(_, need)| !need.is_str())
                        .map(|(glob, _)| entry(&["people_needed", repo, key, glob])),
                ),
                _ => unread.push(entry(&["people_needed", repo, key])),
            }
        }
    }
}

fn all_text(values: &[Value]) -> bool {
    values.iter().all(Value::is_str)
}

fn is_tier(text: &str) -> bool {
    RiskTier::parse(text).is_some()
}

fn risk_rule_reads(rule: &Value) -> bool {
    match rule {
        Value::String(tier) => is_tier(tier),
        Value::Table(fields) => {
            fields
                .get("tier")
                .and_then(Value::as_str)
                .is_some_and(is_tier)
                && fields
                    .iter()
                    .all(|(key, value)| matches!(key.as_str(), "tier" | "label") && value.is_str())
        }
        _ => false,
    }
}

fn entry(keys: &[&str]) -> String {
    keys.iter()
        .map(|key| {
            let bare = !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if bare {
                (*key).to_string()
            } else {
                format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""))
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

//! Desktop inbox preferences: which event kinds appear in the sidebar, and
//! which fire OS notifications.

use super::desktop_settings::ConfigHubFieldDto;
use super::ErConfig;
pub use er_core::config::{InboxConfig, InboxKindMeta, InboxKindToggles, INBOX_KIND_CATALOG};

pub fn inbox_settings_fields(config: &ErConfig) -> Vec<ConfigHubFieldDto> {
    let mut fields = Vec::with_capacity(INBOX_KIND_CATALOG.len() * 2 + 2);
    fields.push(ConfigHubFieldDto::Section {
        title: "Inbox".into(),
    });
    for kind in INBOX_KIND_CATALOG {
        fields.push(ConfigHubFieldDto::Bool {
            key: format!("inbox.show.{}", kind.key),
            label: kind.label.into(),
            description: kind.show_description.into(),
            value: config.inbox.show.get(kind.key),
        });
    }
    fields.push(ConfigHubFieldDto::Section {
        title: "Inbox notifications".into(),
    });
    for kind in INBOX_KIND_CATALOG {
        fields.push(ConfigHubFieldDto::Bool {
            key: format!("inbox.notify.{}", kind.key),
            label: kind.label.into(),
            description: kind.notify_description.into(),
            value: config.inbox.notify.get(kind.key),
        });
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_show_and_notify_every_catalog_kind() {
        let prefs = InboxConfig::default();
        for kind in INBOX_KIND_CATALOG {
            assert!(prefs.shows(kind.key), "{}", kind.key);
            assert!(prefs.notifies(kind.key), "{}", kind.key);
        }
    }

    #[test]
    fn rerequested_follows_review_requested_toggle() {
        let mut prefs = InboxConfig::default();
        prefs.show.review_requested = false;
        prefs.notify.review_requested = false;
        assert!(!prefs.shows("review_rerequested"));
        assert!(!prefs.notifies("review_rerequested"));
        assert!(prefs.shows("pr_closed"));
    }

    #[test]
    fn unknown_kinds_stay_visible_and_do_not_notify() {
        let prefs = InboxConfig::default();
        assert!(prefs.shows("brand_new_kind"));
        assert!(!prefs.notifies("brand_new_kind"));
        assert!(prefs.stores("brand_new_kind"));
        assert!(!prefs.notifies("ai_review_cancelled"));
        assert!(!prefs.notifies("pr_comment_or_mention"));
        assert!(!prefs.notifies("pr_cache_stale"));
        assert!(prefs.shows("review"));
        assert!(!prefs.notifies("review"));
    }

    #[test]
    fn stores_only_when_show_or_notify_is_on() {
        let mut prefs = InboxConfig::default();
        prefs.show.ci_failed = false;
        prefs.notify.ci_failed = false;
        assert!(!prefs.stores("ci_failed"));
        prefs.notify.ci_failed = true;
        assert!(prefs.stores("ci_failed"));
        prefs.notify.ci_failed = false;
        prefs.show.ci_failed = true;
        assert!(prefs.stores("ci_failed"));
    }

    #[test]
    fn catalog_keys_round_trip_through_set() {
        let mut toggles = InboxKindToggles::default();
        for kind in INBOX_KIND_CATALOG {
            assert!(toggles.set(kind.key, false), "missing field {}", kind.key);
            assert!(!toggles.get(kind.key));
        }
        assert!(!toggles.set("not_a_kind", false));
    }

    #[test]
    fn partial_toml_keeps_other_kinds_on() {
        let parsed: InboxConfig = toml::from_str(
            r#"
            [show]
            ci_failed = false
            [notify]
            github_refresh_failed = false
            "#,
        )
        .unwrap();
        assert!(!parsed.show.ci_failed);
        assert!(parsed.show.review_requested);
        assert!(!parsed.notify.github_refresh_failed);
        assert!(parsed.notify.ci_failed);
    }

    #[test]
    fn settings_fields_cover_show_and_notify_for_every_kind() {
        let config = ErConfig::default();
        let fields = inbox_settings_fields(&config);
        let bool_keys: Vec<String> = fields
            .iter()
            .filter_map(|f| match f {
                ConfigHubFieldDto::Bool { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(bool_keys.len(), INBOX_KIND_CATALOG.len() * 2);
        for kind in INBOX_KIND_CATALOG {
            assert!(
                bool_keys
                    .iter()
                    .any(|k| k == &format!("inbox.show.{}", kind.key)),
                "missing show {}",
                kind.key
            );
            assert!(
                bool_keys
                    .iter()
                    .any(|k| k == &format!("inbox.notify.{}", kind.key)),
                "missing notify {}",
                kind.key
            );
        }
    }
}

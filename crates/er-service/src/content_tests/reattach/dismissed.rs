use er_core::dispositions::{DispositionKind, FindingDispositions};

use super::*;

fn dismissed_rows(content: &crate::TabContent) -> Vec<(String, String)> {
    crate::log_resource(content)
        .entries
        .into_iter()
        .filter_map(|entry| match entry {
            wire::LogEntry::Item(item) if item.status == wire::LogStatus::Dismissed => {
                Some((item.id, item.title))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_bucket_with_dispositions_and_no_rounds_loads_its_dismissed_findings() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        let stored = er_core::identity::finding_key("src/a.rs", Some(3), None, "old claim");
        write_sidecar_json::<FindingDispositions>(
            &er_dir,
            json!({ "dispositions": [{
                "key": &stored, "finding_id": "f-1", "file": "src/a.rs", "line_start": 3,
                "title": "old claim", "kind": "wrong", "recorded_at": "2026-12-20T09:00:00Z"
            }] }),
        );
        assert!(!er_dir.join("review-rounds.json").exists());

        handle.send_and_wait_with(refresh(key), WAIT)?;

        assert_eq!(
            dismissed_rows(&*content_of(&handle.view(), key)?),
            [(format!("dismissed:{stored}"), "old claim".to_string())]
        );
        Ok(())
    })
}

#[test]
fn dismissing_a_finding_moves_the_log_to_a_dismissed_row() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_detached(&er_dir);
        handle.send_and_wait_with(refresh(key), WAIT)?;
        let before = content_of(&handle.view(), key)?;
        assert!(dismissed_rows(&before).is_empty());

        let dismiss = Command::DismissFinding {
            context: before.context.clone(),
            finding_id: "gone".to_string(),
            disposition: DispositionKind::Wrong,
            reason: Some("not a bug".to_string()),
            remember: false,
        };
        handle.send_and_wait_with(dismiss, WAIT)?;

        let after = content_of(&handle.view(), key)?;
        assert!(crate::log_version(&after) > crate::log_version(&before));
        let stored = er_core::identity::finding_key("src/a.rs", Some(3), None, "gone");
        assert_eq!(
            dismissed_rows(&after),
            [(format!("dismissed:{stored}"), "gone".to_string())]
        );
        Ok(())
    })
}

use std::path::Path;

use er_core::dispositions::{DispositionKind, FindingDispositions};
use er_core::review::ErReview;
use er_store::sidecar_fixtures::write_sidecar_json;
use er_store::{ArtifactKey, Scope, Slug};
use serde_json::json;

use super::*;
use crate::protocol::Event;

const TITLE: &str = "Unchecked overflow";

fn seed_earlier_dismissals() {
    let slug = Slug::new(&er_core::slug::repo_storage_slug("acme", "widgets")).unwrap();
    let repeat_key = er_core::identity::no_repeat_key("src/a.rs", TITLE);
    let store = er_store::layout::store();
    let yesterday = er_core::clock::format_rfc3339_utc(er_core::clock::now_epoch_secs() - 86_400);
    for number in [4u64, 7] {
        let held: FindingDispositions = serde_json::from_value(json!({
            "dispositions": [{
                "key": format!("k{number}"), "repeat_key": repeat_key, "finding_id": "old",
                "file": "src/a.rs", "title": TITLE, "kind": "wrong",
                "reason": "sums are bounded", "lens": "correctness", "category": "arithmetic",
                "diff_hash": "h", "recorded_at": yesterday,
            }]
        }))
        .unwrap();
        let key = ArtifactKey::<FindingDispositions>::new(
            Scope::Pr {
                repo: slug.clone(),
                number,
            },
            (),
        )
        .unwrap();
        store.write(&key, &held).unwrap();
    }
}

fn notices(events: &std::sync::mpsc::Receiver<Event>, wait: Duration) -> Vec<String> {
    let deadline = Instant::now() + wait;
    let mut told = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(left) {
            Ok(Event::TaskNotice { message, .. }) => told.push(message),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    told
}

#[test]
fn a_third_dismissal_through_the_command_writes_the_rule_entry_and_one_notice() -> anyhow::Result<()>
{
    with_root(|repo| {
        let git = Arc::new(
            FakeGit::default()
                .with_is_merge_in_progress(false)
                .with_current_branch(Ok("feature".to_string()))
                .with_diff_shortstat((0, 0, 0))
                .with_diff_raw(Ok(RAW.to_string()))
                .with_remote_url(Ok("git@github.com:acme/widgets.git".to_string())),
        );
        let handle = actor_over(git);
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let context = content_of(&handle.view(), key)?.context.clone();
        std::fs::create_dir_all(&context.er_dir)?;
        write_sidecar_json::<ErReview>(
            Path::new(&context.er_dir),
            json!({ "version": 1, "diff_hash": context.diff_hash, "created_at": "t0",
                "files": { "src/a.rs": { "risk": "medium", "findings": [{
                    "id": "f-1", "severity": "medium", "title": TITLE, "description": "d",
                    "hunk_index": 0, "line_start": 2, "line_content": "a-new",
                    "lens": "correctness", "category": "arithmetic" }] } } }),
        );
        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        seed_earlier_dismissals();
        let events = handle.subscribe();

        handle.send_and_wait_with(
            Command::DismissFinding {
                context,
                finding_id: "f-1".to_string(),
                disposition: DispositionKind::Wrong,
                reason: Some("it saturates".to_string()),
                remember: false,
            },
            WAIT,
        )?;

        let told = notices(&events, Duration::from_secs(2));
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains(TITLE), "{}", told[0]);
        let memory =
            er_store::kinds::memory::load_memory("acme", "widgets", &er_store::layout::store())
                .expect("the rule wrote no memory");
        assert_eq!(memory.entries.len(), 1);
        let entry = &memory.entries[0];
        assert!(!entry.enabled);
        assert_eq!(
            entry.text,
            "Do not report \"Unchecked overflow\" in src/a.rs: dismissed 3 times as wrong or \
             not worth changing. Reasons given: it saturates; sums are bounded."
        );
        Ok(())
    })
}

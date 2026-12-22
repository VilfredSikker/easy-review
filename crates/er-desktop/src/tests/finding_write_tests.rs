use er_service::test_support::{er_core, er_store};
use std::path::Path;
use std::time::Duration;

use er_core::annotations::ErGithubComments;
use er_core::checklist::ErChecklist;
use er_core::review::ErReview;
use er_core::triage::TriageReview;
use er_protocol::{Annotations, Command, ErErrorKind, PaintedView, Resource, ResourceKey};
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::front_end::TabKey;
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::json;

use super::annotation_write_tests::{annotations, view};
use super::diff_command_tests::{send, with_tab};
use crate::resources::routed::Effects;
use crate::resources::send::apply;
use crate::service::actor_key;
use crate::state::DesktopState;
use er_service::card_asks::PendingAiReply;

fn seed(state: &DesktopState, key: TabKey, tab: &TabDescriptor) -> String {
    let content = state.service.tab_content(key, tab).expect("the loaded tab");
    let (er_dir, comments_dir) = (&content.context.er_dir, &content.context.comments_dir);
    let dir = Path::new(er_dir);
    write_sidecar_json::<ErReview>(
        dir,
        json!({
            "version": 1, "diff_hash": "older", "created_at": "t0",
            "files": { "src/f0.rs": { "risk": "high", "findings": [{
                "id": "f-1", "severity": "high", "title": "claim", "hunk_index": 0, "line_start": 1,
                "responses": [{ "id": "r-1", "timestamp": "t1", "text": "Checked" }]
            }] } }
        }),
    );
    write_sidecar_json::<ErGithubComments>(
        Path::new(comments_dir),
        json!({ "version": 1, "diff_hash": "older", "comments": [{
            "id": "c-1", "file": "src/f0.rs", "hunk_index": 0, "line_start": 1,
            "comment": "Looks off", "source": "local", "finding_ref": "f-1"
        }] }),
    );
    write_sidecar_json::<ErChecklist>(
        dir,
        json!({ "version": 1, "diff_hash": "older", "items": [{ "id": "k-1", "text": "Check the auth path" }] }),
    );
    seed_artifacts(dir);
    reload(state, key, tab);
    er_dir.clone()
}

fn seed_artifacts(dir: &Path) {
    write_sidecar_json::<TriageReview>(
        dir,
        json!({
            "version": 1, "diff_hash": "older", "created_at": "t0", "first_impression": "Small",
            "diff_stats": { "files_changed": 1, "approx_risk": "low", "domains": [] },
            "verdict": { "primary": "general", "experts": [], "rationale": "r", "confidence": "high" },
            "priority_files": []
        }),
    );
    let flows = er_store::DiagramId::new("flows").unwrap_or_else(|e| panic!("{e}"));
    er_store::sidecar_fixtures::write_sidecar_json_slot::<er_core::diagram::ErDiagram>(
        dir,
        flows,
        json!({ "version": 1, "diff_hash": "older", "kind": "flows", "title": "Flow", "mermaid": "graph TD; a-->b" }),
    );
}

fn reload(state: &DesktopState, key: TabKey, tab: &TabDescriptor) {
    let reloaded = state
        .service
        .send_and_wait(&actor_key(tab), er_service::Command::ReloadSidecars { key });
    assert!(reloaded.is_ok(), "{reloaded:?}");
}

fn finding_ids(annotations: &Annotations) -> (Vec<String>, Vec<String>) {
    let ids = |findings: &[er_protocol::Finding]| findings.iter().map(|f| f.id.clone()).collect();
    (
        ids(&annotations.ai.findings),
        ids(&annotations.ai.resolved_findings),
    )
}

fn responses(annotations: &Annotations) -> Vec<String> {
    let all = annotations
        .ai
        .findings
        .iter()
        .chain(&annotations.ai.resolved_findings);
    all.flat_map(|f| f.responses.iter().map(|r| r.body_markdown.clone()))
        .collect()
}

type Check = fn(&Annotations) -> bool;

/// The nine writes, in an order each leaves something for the next, with
/// what each leaves in `annotations(tab)`.
fn writes(key: TabKey, view: &PaintedView) -> Vec<(&'static str, Command, Check)> {
    let tab = er_service::wire_tab_key(key);
    let view = || view.clone();
    let finding_id = || "f-1".to_string();
    vec![
        (
            "resolve_finding",
            Command::SetFindingResolved {
                tab,
                view: view(),
                finding_id: finding_id(),
                resolved: true,
            },
            |a| finding_ids(a).1 == ["f-1"],
        ),
        (
            "unresolve_finding",
            Command::SetFindingResolved {
                tab,
                view: view(),
                finding_id: finding_id(),
                resolved: false,
            },
            |a| finding_ids(a).0 == ["f-1"],
        ),
        (
            "update_finding_response",
            Command::UpdateFindingResponse {
                tab,
                view: view(),
                finding_id: finding_id(),
                response_id: "r-1".into(),
                body: "Rechecked".into(),
            },
            |a| responses(a) == ["Rechecked"],
        ),
        (
            "delete_finding_response",
            Command::DeleteFindingResponse {
                tab,
                view: view(),
                finding_id: finding_id(),
                response_id: "r-1".into(),
            },
            |a| responses(a).is_empty(),
        ),
        (
            "toggle_checklist_item",
            Command::ToggleChecklistItem {
                tab,
                view: view(),
                index: 0,
            },
            |a| {
                a.ai.checklist
                    .as_ref()
                    .is_some_and(|c| c.items.iter().all(|i| i.checked))
            },
        ),
        (
            "remove_finding_thread",
            Command::RemoveFindingThread {
                tab,
                view: view(),
                finding_id: finding_id(),
            },
            |a| a.ai.threads.is_empty(),
        ),
        (
            "delete_diagram",
            Command::DeleteDiagram {
                tab,
                view: view(),
                id: "flows".into(),
            },
            |a| a.ai.diagrams.is_empty(),
        ),
        (
            "delete_review_artifact",
            Command::DeleteReviewArtifact {
                tab,
                view: view(),
                artifact: "triage".into(),
            },
            |a| a.ai.triage.is_none(),
        ),
        (
            "dismiss_finding",
            Command::DismissFinding {
                tab,
                view: view(),
                finding_id: finding_id(),
                disposition: er_protocol::Disposition::Wrong,
                reason: Some("Not reachable".into()),
            },
            |a| finding_ids(a) == (Vec::new(), Vec::new()),
        ),
    ]
}

#[test]
fn each_finding_checklist_and_artifact_write_answers() {
    with_tab(|state, (key, tab)| {
        seed(state, key, &tab);
        let (_, seeded) = annotations(state, key);
        assert_eq!(finding_ids(&seeded).0, ["f-1"], "the seed did not load");
        assert_eq!(seeded.ai.threads.len(), 1, "the linked thread did not load");
        for (name, command, check) in writes(key, &view(state, key)) {
            let (before, _) = annotations(state, key);

            let ack = send(state, name, command);

            assert!(ack.is_ok(), "{name}: {ack:?}");
            let (after, now) = annotations(state, key);
            assert!(after > before, "{name} moved no version");
            assert!(check(&now), "{name} left no change: {:?}", now.ai);
        }
    });
}

#[test]
fn apply_finding_fix_routes_to_the_service_check() {
    with_tab(|state, (key, tab)| {
        seed(state, key, &tab);
        let apply = Command::ApplyFindingFix {
            tab: er_service::wire_tab_key(key),
            view: view(state, key),
            finding_id: "f-1".into(),
        };

        let refused = send(state, "apply_finding_fix", apply);

        let error = refused.err();
        assert!(
            error
                .as_ref()
                .is_some_and(|e| e.message.contains("does not match")),
            "{error:?}"
        );
        assert_eq!(finding_ids(&annotations(state, key).1).0, ["f-1"]);
    });
}

#[test]
fn a_finding_resolve_moves_the_annotations_once_across_the_next_tick() {
    with_tab(|state, (key, tab)| {
        seed(state, key, &tab);
        crate::resources::tick::run(state);
        let (before, _) = annotations(state, key);
        let resolve = writes(key, &view(state, key)).swap_remove(0).1;
        let resolved = send(state, "resolve", resolve);
        assert!(resolved.is_ok(), "{resolved:?}");
        let (written, _) = annotations(state, key);
        assert!(written > before, "the resolve moved no version");

        crate::resources::tick::run(state);
        std::thread::sleep(Duration::from_millis(500));

        assert_eq!(
            annotations(state, key).0,
            written,
            "the tick read the write back"
        );
    });
}

#[test]
fn a_review_delete_waits_for_no_review_flow() {
    with_tab(|state, (key, tab)| {
        let er_dir = seed(state, key, &tab);
        let scope = er_store::Scope::dir(&er_dir).unwrap_or_else(|e| panic!("{e}"));
        let store = er_store::layout::store();
        let lease = store
            .lease(&scope, Duration::ZERO, "review flow")
            .unwrap_or_else(|e| panic!("{e}"));
        let delete = || Command::DeleteReviewArtifact {
            tab: er_service::wire_tab_key(key),
            view: view(state, key),
            artifact: "review".into(),
        };

        let refused = send(state, "delete review", delete());

        assert!(
            refused.is_err(),
            "the held bucket lost its review: {refused:?}"
        );
        reload(state, key, &tab);
        assert_eq!(
            finding_ids(&annotations(state, key).1).0,
            ["f-1"],
            "the review went"
        );
        drop(lease);
        let deleted = send(state, "delete review", delete());
        assert!(deleted.is_ok(), "{deleted:?}");
        assert!(
            finding_ids(&annotations(state, key).1).0.is_empty(),
            "the review stayed"
        );
    });
}

#[test]
fn a_delete_painted_in_another_mode_of_the_tab_is_refused() {
    with_tab(|state, (key, tab)| {
        let painted = view(state, key);
        let switched = send(
            state,
            "set_diff_mode",
            Command::SetDiffMode {
                tab: er_service::wire_tab_key(key),
                mode: "staged".into(),
                pr_number: None,
            },
        );
        assert!(switched.is_ok(), "{switched:?}");
        let content = state
            .service
            .tab_content(key, &tab)
            .expect("the staged tab");
        let shown = Path::new(&content.context.er_dir).to_path_buf();
        seed_artifacts(&shown);
        let diagram = shown.join("diagrams").join("flows.json");
        assert!(
            diagram.exists(),
            "the seed wrote no diagram at {}",
            diagram.display()
        );
        let wire = er_service::wire_tab_key(key);

        let deletes = [
            Command::DeleteDiagram {
                tab: wire,
                view: painted.clone(),
                id: "flows".into(),
            },
            Command::DeleteReviewArtifact {
                tab: wire,
                view: painted.clone(),
                artifact: "triage".into(),
            },
        ];
        for delete in deletes {
            let refused = send(state, "stale delete", delete);
            let kind = refused.as_ref().err().map(|e| e.kind);
            assert_eq!(kind, Some(ErErrorKind::Refused), "{refused:?}");
        }

        assert!(diagram.exists(), "the stale delete removed the diagram");
        reload(state, key, &tab);
        assert!(
            annotations(state, key).1.ai.triage.is_some(),
            "the stale delete removed triage"
        );
    });
}

#[test]
fn removing_a_finding_thread_drops_its_pending_ai_reply_from_jobs() {
    with_tab(|state, (key, tab)| {
        seed(state, key, &tab);
        let reply = PendingAiReply {
            started_at_ms: 1,
            ai_action: Some(er_core::annotations::AI_ACTION_ASK),
        };
        state.pending_ai_replies.insert("c-1".into(), reply);
        let remove = Command::RemoveFindingThread {
            tab: er_service::wire_tab_key(key),
            view: view(state, key),
            finding_id: "f-1".into(),
        };

        let ack = send(state, "remove finding thread", remove).unwrap_or_else(|e| panic!("{e:?}"));

        let jobs =
            crate::resources::fetch(state, ResourceKey::Jobs).unwrap_or_else(|e| panic!("{e:?}"));
        let Resource::Jobs(listed) = jobs.value else {
            panic!("not jobs: {:?}", jobs.value);
        };
        assert!(
            listed.ai_replies.is_empty(),
            "the thinking reply stayed: {listed:?}"
        );
        let named = ack
            .changed
            .iter()
            .any(|c| c.key == ResourceKey::Jobs && c.version == jobs.version);
        assert!(named, "{ack:?}");
    });
}

fn stored_first_item_checked(er_dir: &str) -> bool {
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(er_dir).unwrap_or_else(|e| panic!("{e}"));
    match er_store::kinds::checklist_store::load_checklist(&store, &scope) {
        Ok(er_store::Loaded::Found(stored)) => stored.value.items[0].checked,
        other => panic!("no stored checklist: {other:?}"),
    }
}

#[test]
fn two_checklist_toggles_sent_together_flip_the_item_twice() {
    with_tab(|state, (key, tab)| {
        let er_dir = seed(state, key, &tab);
        let toggle = || Command::ToggleChecklistItem {
            tab: er_service::wire_tab_key(key),
            view: view(state, key),
            index: 0,
        };
        let send_now = |command: Command| {
            let effects = Effects {
                notify: &|_, _| {},
                check_update: || panic!("no update check in this test"),
                webviews: &crate::browser_webview::NoWebviews,
                pick_folder: &|| None,
            };
            apply(state, command, &effects).map(|applied| applied.ack)
        };
        let rounds = 20;
        let mut flipped_once = 0;
        for _ in 0..rounds {
            let before = stored_first_item_checked(&er_dir);
            let (first, second) = (toggle(), toggle());
            let barrier = std::sync::Barrier::new(2);
            let acks = std::thread::scope(|scope| {
                let sent = [first, second].map(|command| {
                    let (barrier, send_now) = (&barrier, &send_now);
                    scope.spawn(move || {
                        barrier.wait();
                        send_now(command)
                    })
                });
                sent.map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|_| panic!("a toggle panicked"))
                })
            });
            for ack in acks {
                assert!(ack.is_ok(), "{ack:?}");
            }
            if stored_first_item_checked(&er_dir) != before {
                flipped_once += 1;
            }
        }
        assert_eq!(
            flipped_once, 0,
            "{flipped_once} of {rounds} rounds of two toggles sent together flipped the item once"
        );
    });
}

fn memory_key() -> ResourceKey {
    ResourceKey::Memory {
        remote: "acme/widgets".into(),
    }
}

fn memory(state: &DesktopState) -> (u64, er_protocol::Memory) {
    let fetched = crate::resources::fetch(state, memory_key()).unwrap_or_else(|e| panic!("{e:?}"));
    match fetched.value {
        Resource::Memory(memory) => (fetched.version.0, memory),
        other => panic!("not memory: {other:?}"),
    }
}

fn moved(ack: &er_protocol::Ack, key: &ResourceKey) -> Option<u64> {
    ack.changed
        .iter()
        .find(|change| &change.key == key)
        .map(|change| change.version.0)
}

#[test]
fn a_memory_edit_answers_with_the_memory_version_it_moved() {
    with_tab(|state, _| {
        let (before, held) = memory(state);
        assert!(held.entries.is_empty());
        let add = Command::EditMemory {
            remote: "acme/widgets".into(),
            edit: er_protocol::MemoryEdit::Add {
                text: "Prefer early returns".into(),
            },
        };

        let ack = send(state, "edit_memory", add).unwrap_or_else(|e| panic!("{e:?}"));

        let version = moved(&ack, &memory_key()).unwrap_or_else(|| panic!("{ack:?}"));
        assert!(version > before);
        let (now, after) = memory(state);
        assert_eq!(now, version);
        assert_eq!(after.entries.len(), 1);
        assert!(state.app_owner.publish().is_empty());
        assert_eq!(memory(state).0, version);
    });
}

#[test]
fn a_refused_memory_edit_answers_with_the_refusal_and_moves_nothing() {
    with_tab(|state, _| {
        let (before, _) = memory(state);
        let add = Command::EditMemory {
            remote: "acme/widgets".into(),
            edit: er_protocol::MemoryEdit::Add { text: " ".into() },
        };

        let refused = send(state, "edit_memory", add);

        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(memory(state).0, before);
    });
}

#[test]
fn a_remembered_dismissal_answers_with_the_annotations_and_memory_it_moved() {
    with_tab(|state, (key, tab)| {
        seed(state, key, &tab);
        let (memory_before, _) = memory(state);
        let (annotations_before, _) = annotations(state, key);
        let remember = Command::DismissFindingAndRemember {
            tab: er_service::wire_tab_key(key),
            view: view(state, key),
            finding_id: "f-1".into(),
            disposition: er_protocol::Disposition::Intentional,
            reason: "The caller checks it".into(),
        };

        let ack = send(state, "dismiss_finding_and_remember", remember)
            .unwrap_or_else(|e| panic!("{e:?}"));

        let annotations_key = ResourceKey::Annotations {
            tab: er_service::wire_tab_key(key),
        };
        let annotated = moved(&ack, &annotations_key).unwrap_or_else(|| panic!("{ack:?}"));
        assert!(annotated > annotations_before);
        let remembered = moved(&ack, &memory_key()).unwrap_or_else(|| panic!("{ack:?}"));
        assert!(remembered > memory_before);
        let (_, held) = memory(state);
        assert_eq!(held.entries.len(), 1);
        assert!(held.entries[0].enabled);
        assert!(held.entries[0]
            .text
            .ends_with("Reason given: The caller checks it"));
        assert_eq!(
            finding_ids(&annotations(state, key).1),
            (Vec::new(), Vec::new())
        );
    });
}

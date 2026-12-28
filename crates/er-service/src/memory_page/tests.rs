use super::*;
use er_core::dispositions::{DispositionKind, FindingDisposition};

fn context(bucket: &std::path::Path) -> TabContext {
    TabContext {
        er_dir: bucket.to_string_lossy().into_owned(),
        comments_dir: bucket.to_string_lossy().into_owned(),
        is_remote: true,
        repo_root: String::new(),
        base_branch: "main".to_string(),
        scope: "pr".to_string(),
        remote_repo: Some("acme/widgets".to_string()),
        pr_number: Some(42),
        pr_head_ref: None,
        local_branch_view: None,
        checkout_root: None,
        branch_diff_hash: String::new(),
        diff_hash: "hash".to_string(),
        head_oid: None,
    }
}

fn in_storage(test: impl FnOnce(&TabContext)) {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), || {
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        test(&context(&bucket));
    });
}

fn seed_finding(ctx: &TabContext) {
    er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
        std::path::Path::new(&ctx.er_dir),
        serde_json::json!({
            "version": 1, "diff_hash": "hash",
            "files": { "src/a.rs": { "risk": "high", "findings": [{
                "id": "f-1", "severity": "high", "title": "Missing check", "line_start": 7
            }] } }
        }),
    );
}

fn dispositions(ctx: &TabContext) -> Vec<FindingDisposition> {
    er_store::layout::read_found::<er_core::dispositions::FindingDispositions>(&ctx.er_dir, ())
        .map(|held| held.dispositions)
        .unwrap_or_default()
}

fn add(text: &str) -> wire::MemoryEdit {
    wire::MemoryEdit::Add { text: text.into() }
}

#[test]
fn an_added_entry_reads_back_as_a_sent_user_row() {
    in_storage(|_| {
        edit_memory("acme/widgets", add("Prefer early returns")).unwrap();
        let memory = memory_resource("acme/widgets");
        assert_eq!(memory.repo, "acme/widgets");
        assert_eq!(memory.not_sent, 0);
        let row = &memory.entries[0];
        assert_eq!(row.text, "Prefer early returns");
        assert_eq!(row.source, wire::MemorySource::User);
        assert!(row.enabled && row.sent && !row.edited);
        assert!(memory_resource("other/widgets").entries.is_empty());
    });
}

#[test]
fn a_disabled_entry_is_listed_but_not_sent() {
    in_storage(|_| {
        edit_memory("acme/widgets", add("Prefer early returns")).unwrap();
        let id = memory_resource("acme/widgets").entries[0].id.clone();
        let off = wire::MemoryEdit::SetEnabled {
            id: id.clone(),
            enabled: false,
        };
        edit_memory("acme/widgets", off).unwrap();
        let row = &memory_resource("acme/widgets").entries[0];
        assert!(!row.enabled && !row.sent);
        edit_memory("acme/widgets", wire::MemoryEdit::Delete { id }).unwrap();
        assert!(memory_resource("acme/widgets").entries.is_empty());
    });
}

#[test]
fn a_refused_edit_writes_nothing_and_says_why() {
    in_storage(|_| {
        let refused = edit_memory("acme/widgets", add("   ")).unwrap_err();
        assert!(refused.contains("needs some text"), "{refused}");
        let missing = wire::MemoryEdit::Delete { id: "nope".into() };
        assert!(edit_memory("acme/widgets", missing).is_err());
        assert!(memory_resource("acme/widgets").entries.is_empty());
        assert!(edit_memory("not a repo", add("x")).is_err());
    });
}

#[test]
fn entries_over_the_prompt_cap_count_as_not_sent() {
    in_storage(|_| {
        for n in 0..=memory::MEMORY_PROMPT_MAX_ENTRIES {
            edit_memory("acme/widgets", add(&format!("entry {n}"))).unwrap();
        }
        let memory = memory_resource("acme/widgets");
        assert_eq!(memory.not_sent, 1);
        assert_eq!(memory.entries.iter().filter(|row| !row.sent).count(), 1);
    });
}

#[test]
fn dismiss_and_remember_records_the_disposition_and_an_enabled_entry() {
    in_storage(|ctx| {
        seed_finding(ctx);
        dismiss(
            &er_git::CliGit,
            ctx,
            "f-1",
            DispositionKind::Intentional,
            Some("the caller checks it"),
            true,
        )
        .unwrap();
        let held = dispositions(ctx);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].kind, DispositionKind::Intentional);
        assert_eq!(held[0].reason.as_deref(), Some("the caller checks it"));
        let memory = memory_resource("acme/widgets");
        assert_eq!(memory.entries.len(), 1);
        let row = &memory.entries[0];
        assert_eq!(row.source, wire::MemorySource::User);
        assert!(row.enabled && row.sent);
        assert_eq!(row.evidence, 1);
        assert_eq!(
            row.text,
            "Do not report \"Missing check\" in src/a.rs: dismissed as intentional. Reason given: the caller checks it"
        );
        assert_eq!(row.scope.as_deref(), Some("src/**"));
        let detail = row.evidence_detail.as_ref().unwrap();
        assert_eq!(detail.len(), 1);
        assert_eq!(detail[0].pr, Some(42));
        assert_eq!(detail[0].disposition, wire::Disposition::Intentional);
        assert_eq!(row.proposed_by, None);
        assert_eq!(row.from_contributor, None);
        assert_eq!(row.used_30d, Some(0));
        assert_eq!(row.last_used, None);
    });
}

#[test]
fn a_plain_dismiss_remembers_nothing() {
    in_storage(|ctx| {
        seed_finding(ctx);
        dismiss(
            &er_git::CliGit,
            ctx,
            "f-1",
            DispositionKind::Wrong,
            Some("why"),
            false,
        )
        .unwrap();
        assert_eq!(dispositions(ctx).len(), 1);
        assert!(memory_resource("acme/widgets").entries.is_empty());
    });
}

#[test]
fn remembering_without_a_reason_is_refused_before_anything_is_dismissed() {
    in_storage(|ctx| {
        seed_finding(ctx);
        for (kind, reason) in [
            (DispositionKind::Wrong, None),
            (DispositionKind::Wrong, Some("  ")),
            (DispositionKind::Fixed, Some("guarded")),
        ] {
            assert!(dismiss(&er_git::CliGit, ctx, "f-1", kind, reason, true).is_err());
        }
        assert!(dispositions(ctx).is_empty());
        assert!(memory_resource("acme/widgets").entries.is_empty());
    });
}

#[test]
fn a_tab_with_no_repository_cannot_remember() {
    in_storage(|ctx| {
        seed_finding(ctx);
        let mut local = ctx.clone();
        local.remote_repo = None;
        let refused = dismiss(
            &er_git::CliGit,
            &local,
            "f-1",
            DispositionKind::Wrong,
            Some("why"),
            true,
        );
        assert!(refused.is_err());
        assert!(dispositions(ctx).is_empty());
    });
}

fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn still_holds_the_finding(ctx: &TabContext) -> bool {
    files_under(std::path::Path::new(&ctx.er_dir))
        .iter()
        .any(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("\"f-1\"")))
}

#[test]
fn a_memory_file_that_cannot_be_written_refuses_before_the_dismissal() {
    in_storage(|ctx| {
        seed_finding(ctx);
        edit_memory("acme/widgets", add("Prefer early returns")).unwrap();
        let root = er_store::root::storage_root();
        let file = files_under(&root)
            .into_iter()
            .find(|path| {
                std::fs::read_to_string(path)
                    .is_ok_and(|text| text.contains("Prefer early returns"))
            })
            .unwrap();
        let foreign = std::fs::read_to_string(&file)
            .unwrap()
            .replace("\"acme/widgets\"", "\"other/widgets\"");
        std::fs::write(&file, foreign).unwrap();
        let refused = dismiss(
            &er_git::CliGit,
            ctx,
            "f-1",
            DispositionKind::Wrong,
            Some("why"),
            true,
        )
        .unwrap_err();
        assert!(
            refused.to_string().contains("nothing was dismissed"),
            "{refused}"
        );
        assert!(dispositions(ctx).is_empty());
        assert!(still_holds_the_finding(ctx));
    });
}

#[test]
fn a_finding_er_cannot_locate_is_refused_before_the_dismissal() {
    in_storage(|ctx| {
        seed_finding(ctx);
        let refused = dismiss(
            &er_git::CliGit,
            ctx,
            "f-unknown",
            DispositionKind::Wrong,
            Some("why"),
            true,
        )
        .unwrap_err();
        assert!(
            refused.to_string().contains("nothing was dismissed"),
            "{refused}"
        );
        assert!(dispositions(ctx).is_empty());
        assert!(still_holds_the_finding(ctx));
        assert!(memory_resource("acme/widgets").entries.is_empty());
    });
}

#[test]
fn an_agents_proposal_is_told_apart_from_a_persons_entry() {
    in_storage(|_| {
        crate::headless::repo_memory::propose_memory_entries(
            &store(),
            "acme",
            "widgets",
            &["Keep SQL in one module.".to_string()],
        )
        .unwrap();
        edit_memory("acme/widgets", add("Prefer early returns")).unwrap();
        let source = |text: &str| {
            let rows = memory_resource("acme/widgets").entries;
            let row = rows.into_iter().find(|row| row.text == text).unwrap();
            (row.source, row.id)
        };
        assert_eq!(source("Prefer early returns").0, wire::MemorySource::User);
        let (from, id) = source("Keep SQL in one module.");
        assert_eq!(from, wire::MemorySource::Agent);

        edit_memory(
            "acme/widgets",
            wire::MemoryEdit::SetEnabled { id, enabled: true },
        )
        .unwrap();
        assert_eq!(
            source("Keep SQL in one module.").0,
            wire::MemorySource::Agent
        );
    });
}

fn journal() -> Vec<er_core::activity::ActivityEntry> {
    crate::activity::tests::entries(&store(), "acme", "widgets")
}

#[test]
fn each_memory_edit_is_journaled_as_the_user_and_a_refused_one_is_not() {
    use er_core::activity::{ActivityArea, ActivityResult, ActivityTrigger};
    in_storage(|_| {
        edit_memory("acme/widgets", add("Prefer early returns")).unwrap();
        let id = memory_resource("acme/widgets").entries[0].id.clone();
        assert!(edit_memory("acme/widgets", add("   ")).is_err());
        assert!(edit_memory(
            "acme/widgets",
            wire::MemoryEdit::Delete { id: "nope".into() }
        )
        .is_err());
        let held = journal();
        assert_eq!(held.len(), 1, "{held:#?}");
        assert_eq!(held[0].area, ActivityArea::Memory);
        assert_eq!(held[0].change.kind, "memory_added");
        assert_eq!(held[0].change.subjects, std::slice::from_ref(&id));
        assert_eq!(
            held[0].trigger,
            ActivityTrigger::User {
                action: "add_memory".into()
            }
        );
        assert_eq!(held[0].result, ActivityResult::Applied);
        edit_memory(
            "acme/widgets",
            wire::MemoryEdit::SetEnabled {
                id: id.clone(),
                enabled: false,
            },
        )
        .unwrap();
        let held = journal();
        assert_eq!(held.len(), 2);
        assert_eq!(held[1].change.kind, "memory_disabled");
        assert_eq!(
            held[1].trigger,
            ActivityTrigger::User {
                action: "disable_memory".into()
            }
        );
    });
}

#[test]
fn dismiss_and_remember_is_journaled_as_kept() {
    use er_core::activity::{ActivityArea, ActivityResult, ActivityTrigger};
    in_storage(|ctx| {
        seed_finding(ctx);
        dismiss(
            &er_git::CliGit,
            ctx,
            "f-1",
            DispositionKind::Intentional,
            Some("the caller checks it"),
            true,
        )
        .unwrap();
        let held = journal();
        assert_eq!(held.len(), 1, "{held:#?}");
        assert_eq!(held[0].area, ActivityArea::Memory);
        assert_eq!(held[0].change.kind, "memory_added");
        assert_eq!(
            held[0].trigger,
            ActivityTrigger::User {
                action: "dismiss_finding".into()
            }
        );
        assert_eq!(held[0].result, ActivityResult::Kept);
    });
}

fn damage_journal() {
    let key = er_store::kinds::activity::journal_key("acme", "widgets").unwrap();
    let path = store().path(&key);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ not json").unwrap();
}

#[test]
fn an_edit_or_a_remembered_dismissal_reports_a_missed_journal_entry() {
    in_storage(|ctx| {
        assert_eq!(
            edit_memory("acme/widgets", add("Prefer early returns")).unwrap(),
            None
        );
        damage_journal();
        let missed = edit_memory("acme/widgets", add("Keep SQL in one module")).unwrap();
        assert!(missed.unwrap().contains("journal did not record"));
        seed_finding(ctx);
        let missed = dismiss(
            &er_git::CliGit,
            ctx,
            "f-1",
            DispositionKind::Intentional,
            Some("the caller checks it"),
            true,
        )
        .unwrap();
        assert!(missed.unwrap().contains("journal did not record"));
        assert_eq!(memory_resource("acme/widgets").entries.len(), 3);
    });
}

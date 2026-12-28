use er_protocol::{
    Ack, AvailableBranches, AvailablePrs, Branch, Branches, BrowserLayout, BrowserNav,
    BrowserNavFailure, BrowserView, Command, ConfigFieldValue, ConfigPatch, ErError, ErErrorKind,
    Inbox, InboxItem, InboxTarget, ModelUpsert, Notice, NoticeLevel, Panel, Panels, PrRow, Project,
    ProjectPrs, ProjectReviewSettingsPatch, Projects, Prs, Resource, ResourceChanged, ResourceKey,
    ResourceVersion, ScopeStat, TabDiff, TabKey, TabKind, TabRow, TabView, Tabs, UninstallOptions,
    Versioned, Worktree, Worktrees,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use ts_rs::{Config, TS};

fn assert_wire<T>(value: &T, json: &str) -> serde_json::Result<()>
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(serde_json::to_string(value)?, json);
    assert_eq!(&serde_json::from_str::<T>(json)?, value);
    Ok(())
}

#[test]
fn a_tab_key_is_a_bare_number() -> serde_json::Result<()> {
    assert_wire(&TabKey(7), "7")
}

#[test]
fn a_resource_version_is_a_bare_number() -> serde_json::Result<()> {
    assert_wire(&ResourceVersion(42), "42")
}

#[test]
fn an_ack_names_what_changed_and_what_was_created() -> serde_json::Result<()> {
    assert_wire(&Ack::default(), r#"{"changed":[],"created":null}"#)?;
    assert_wire(
        &Ack {
            changed: Vec::new(),
            created: Some("q-1".into()),
        },
        r#"{"changed":[],"created":"q-1"}"#,
    )
}

#[test]
fn an_error_carries_its_kind_and_message() -> serde_json::Result<()> {
    let kinds = [
        (ErErrorKind::NotFound, "not_found"),
        (ErErrorKind::Moved, "moved"),
        (ErErrorKind::Stale, "stale"),
        (ErErrorKind::Refused, "refused"),
        (ErErrorKind::Timeout, "timeout"),
        (ErErrorKind::Disconnected, "disconnected"),
        (ErErrorKind::Github, "github"),
        (ErErrorKind::Invalid, "invalid"),
        (ErErrorKind::Unsupported, "unsupported"),
        (ErErrorKind::Internal, "internal"),
    ];
    for (kind, wire) in kinds {
        let error = ErError {
            kind,
            message: "no such tab".into(),
        };
        assert_wire(
            &error,
            &format!(r#"{{"kind":"{wire}","message":"no such tab"}}"#),
        )?;
    }
    Ok(())
}

#[test]
fn the_tabs_resource_is_tagged_by_its_key() -> serde_json::Result<()> {
    assert_wire(&ResourceKey::Tabs, r#"{"kind":"tabs"}"#)?;
    assert_wire(
        &ResourceChanged {
            key: ResourceKey::Tabs,
            version: ResourceVersion(3),
        },
        r#"{"key":{"kind":"tabs"},"version":3}"#,
    )?;
    assert_wire(
        &Versioned {
            key: ResourceKey::Tabs,
            version: ResourceVersion(3),
            value: Resource::Tabs(Tabs {
                tabs: vec![TabRow {
                    key: TabKey(2),
                    kind: TabKind::RemotePr,
                    label: "gadgets#9".into(),
                    repo_root: String::new(),
                    branch: None,
                    pr_number: Some(9),
                    remote: Some("acme/gadgets".into()),
                    live_branch: None,
                    change_token: String::new(),
                }],
                active: Some(TabKey(2)),
            }),
        },
        r#"{"key":{"kind":"tabs"},"version":3,"value":{"kind":"tabs","tabs":[{"key":2,"kind":"remote_pr","label":"gadgets#9","repo_root":"","branch":null,"pr_number":9,"remote":"acme/gadgets","live_branch":null,"change_token":""}],"active":2}}"#,
    )
}

#[test]
fn the_tab_commands_and_the_view_key_are_tagged() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::View { tab: TabKey(4) },
        r#"{"kind":"view","tab":4}"#,
    )?;
    assert_wire(&Command::NewTab, r#"{"kind":"new_tab"}"#)?;
    assert_wire(
        &Command::ReorderTabs {
            key: TabKey(4),
            to_idx: 0,
        },
        r#"{"kind":"reorder_tabs","key":4,"toIdx":0}"#,
    )?;
    assert_wire(
        &Command::OpenPrReview {
            project_id: "p".into(),
            pr_number: 12,
            replace: false,
        },
        r#"{"kind":"open_pr_review","projectId":"p","prNumber":12,"replace":false}"#,
    )?;
    assert_wire(
        &Resource::View(TabView {
            browser: BrowserView {
                url: "http://localhost:5173".into(),
                layout: BrowserLayout::Split,
                split_ratio: 0.5,
                annotate_mode: false,
                show_tooltips: true,
                nav: BrowserNav::default(),
                annotation_input_isolated: true,
                draft: None,
            },
        }),
        r#"{"kind":"view","browser":{"url":"http://localhost:5173","layout":"split","split_ratio":0.5,"annotate_mode":false,"show_tooltips":true,"nav":{"generation":0,"navigation":0,"document":0,"requested_url":null,"committed_url":null,"title":null,"loading":false,"can_go_back":false,"can_go_forward":false,"failure":null,"opened_externally":null,"popups_opened":0},"annotation_input_isolated":true,"draft":null}}"#,
    )
}

#[test]
fn the_navigation_state_and_its_commands_are_on_the_wire() -> serde_json::Result<()> {
    assert_wire(
        &BrowserNav {
            generation: 3,
            navigation: 7,
            document: 5,
            requested_url: None,
            committed_url: Some("http://localhost:5173/spa.html#doc-id".into()),
            title: Some("Ledger".into()),
            loading: false,
            can_go_back: true,
            can_go_forward: false,
            failure: Some(BrowserNavFailure {
                url: "http://localhost:9/".into(),
                message: "The page did not load.".into(),
            }),
            opened_externally: Some("https://example.com/".into()),
            popups_opened: 2,
        },
        r#"{"generation":3,"navigation":7,"document":5,"requested_url":null,"committed_url":"http://localhost:5173/spa.html#doc-id","title":"Ledger","loading":false,"can_go_back":true,"can_go_forward":false,"failure":{"url":"http://localhost:9/","message":"The page did not load."},"opened_externally":"https://example.com/","popups_opened":2}"#,
    )?;
    assert_wire(
        &Command::BrowserNavigate {
            tab: TabKey(4),
            input: "localhost:3000/x".into(),
        },
        r#"{"kind":"browser_navigate","tab":4,"input":"localhost:3000/x"}"#,
    )?;
    for (command, kind) in [
        (Command::BrowserBack { tab: TabKey(4) }, "browser_back"),
        (
            Command::BrowserForward { tab: TabKey(4) },
            "browser_forward",
        ),
        (Command::BrowserStop { tab: TabKey(4) }, "browser_stop"),
        (Command::BrowserReload { tab: TabKey(4) }, "browser_reload"),
    ] {
        assert_wire(&command, &format!(r#"{{"kind":"{kind}","tab":4}}"#))?;
    }
    Ok(())
}

#[test]
fn a_settings_command_is_tagged_and_camel_cased() -> serde_json::Result<()> {
    assert_wire(&ResourceKey::Settings, r#"{"kind":"settings"}"#)?;
    assert_wire(&Command::ReloadSettings, r#"{"kind":"reload_settings"}"#)?;
    assert_wire(
        &Command::ApplyConfigPatch {
            key: "display.theme".into(),
            value: ConfigFieldValue::String("paper".into()),
        },
        r#"{"kind":"apply_config_patch","key":"display.theme","value":"paper"}"#,
    )?;
    assert_wire(
        &Command::ApplyConfigPatch {
            key: "agent.max_concurrent_reviews".into(),
            value: ConfigFieldValue::Number(3),
        },
        r#"{"kind":"apply_config_patch","key":"agent.max_concurrent_reviews","value":3}"#,
    )?;
    assert_wire(
        &Command::ApplyConfigPatches {
            patches: vec![
                ConfigPatch {
                    key: "inbox.show.ci_failed".into(),
                    value: ConfigFieldValue::Bool(false),
                },
                ConfigPatch {
                    key: "inbox.notify.ci_failed".into(),
                    value: ConfigFieldValue::Bool(false),
                },
            ],
        },
        r#"{"kind":"apply_config_patches","patches":[{"key":"inbox.show.ci_failed","value":false},{"key":"inbox.notify.ci_failed","value":false}]}"#,
    )?;
    assert_wire(
        &Command::UpsertAiModel {
            provider_id: "codex".into(),
            model: ModelUpsert {
                id: "m".into(),
                original_id: None,
                label: None,
                description: None,
                args: "--model m".into(),
                effort_levels: vec!["high".into()],
                cost_per_1k_in: None,
                cost_per_1k_out: None,
                avg_latency_ms: None,
            },
        },
        r#"{"kind":"upsert_ai_model","providerId":"codex","model":{"id":"m","originalId":null,"label":null,"description":null,"args":"--model m","effortLevels":["high"],"costPer1kIn":null,"costPer1kOut":null,"avgLatencyMs":null}}"#,
    )?;
    assert_wire(
        &Command::RunUninstall {
            options: UninstallOptions {
                remove_config: true,
                remove_data: true,
                remove_cache: false,
                remove_binaries: false,
                remove_desktop_app: true,
            },
        },
        r#"{"kind":"run_uninstall","options":{"removeConfig":true,"removeData":true,"removeCache":false,"removeBinaries":false,"removeDesktopApp":true}}"#,
    )
}

#[test]
fn a_risk_key_and_load_carry_the_repo() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::Risk {
            key: "github.com/acme/widgets".into(),
        },
        r#"{"kind":"risk","key":"github.com/acme/widgets"}"#,
    )?;
    assert_wire(
        &Command::LoadRisk {
            repo_root: "/work/widgets".into(),
            remote_repo: None,
            paths: vec!["src/a.rs".into()],
        },
        r#"{"kind":"load_risk","repoRoot":"/work/widgets","remoteRepo":null,"paths":["src/a.rs"]}"#,
    )
}

#[test]
fn a_notice_carries_its_sequence_level_and_text() -> serde_json::Result<()> {
    assert_wire(
        &Notice {
            seq: 4,
            level: NoticeLevel::Info,
            message: "Include {prompt} in args".into(),
            long: false,
        },
        r#"{"seq":4,"level":"info","message":"Include {prompt} in args","long":false}"#,
    )?;
    assert_wire(
        &Notice {
            seq: 5,
            level: NoticeLevel::Success,
            message: "Codex: 12 models".into(),
            long: true,
        },
        r#"{"seq":5,"level":"success","message":"Codex: 12 models","long":true}"#,
    )
}

#[test]
fn the_session_commands_are_tagged_and_carry_no_persist_flag() -> serde_json::Result<()> {
    assert_wire(&ResourceKey::Session, r#"{"kind":"session"}"#)?;
    assert_wire(&ResourceKey::Panels, r#"{"kind":"panels"}"#)?;
    assert_wire(
        &Command::SetAiSelection {
            provider_id: "codex".into(),
            model_id: Some("m".into()),
            effort: None,
        },
        r#"{"kind":"set_ai_selection","providerId":"codex","modelId":"m","effort":null}"#,
    )?;
    assert_wire(
        &Command::SetAiEffort {
            effort: Some("high".into()),
        },
        r#"{"kind":"set_ai_effort","effort":"high"}"#,
    )?;
    assert_wire(&Command::CheckAppUpdate, r#"{"kind":"check_app_update"}"#)?;
    assert_wire(
        &Command::TogglePanel { panel: Panel::Tree },
        r#"{"kind":"toggle_panel","panel":"tree"}"#,
    )?;
    assert_wire(
        &Resource::Panels(Panels {
            left: true,
            tree: false,
            right: true,
        }),
        r#"{"kind":"panels","left":true,"tree":false,"right":true}"#,
    )
}

#[test]
fn wire_integers_are_typescript_numbers() {
    let cfg = Config::new();
    assert_eq!(TabKey::inline(&cfg), "number");
    assert_eq!(ResourceVersion::inline(&cfg), "number");
    assert_eq!(ConfigFieldValue::inline(&cfg), "boolean | string | number");
    assert!(Notice::inline(&cfg).contains("seq: number"));
    assert!(
        Branch::decl(&cfg).contains("prNumber: number | null"),
        "{}",
        Branch::decl(&cfg)
    );
    assert!(PrRow::decl(&cfg).contains("number: number,"));
    assert!(Prs::decl(&cfg).contains("fetchedAtMs: number | null"));
    assert!(ProjectPrs::decl(&cfg).contains("toReview: number[]"));
    assert!(Command::decl(&cfg).contains("\"save_pr\", project: string, number: number"));
    let inbox = Inbox::decl(&cfg);
    assert!(inbox.contains("unreadCount: number,"), "{inbox}");
    assert!(inbox.contains("lastRefreshMs: number"), "{inbox}");
    let item = InboxItem::decl(&cfg);
    assert!(item.contains("createdAtMs: number,"), "{item}");
    assert!(item.contains("readAtMs: number | null"), "{item}");
    assert!(InboxTarget::decl(&cfg).contains("prNumber: number | null"));
}

#[test]
fn the_inbox_resource_is_one_app_wide_key() -> serde_json::Result<()> {
    assert_wire(&ResourceKey::Inbox, r#"{"kind":"inbox"}"#)?;
    assert_wire(
        &Resource::Inbox(Inbox {
            items: vec![InboxItem {
                id: "i-1".into(),
                kind: "ci_failed".into(),
                category: "ci".into(),
                severity: "warning".into(),
                title: "CI failed".into(),
                body: "lint".into(),
                source: "github".into(),
                target: InboxTarget {
                    project_id: Some("er".into()),
                    repo_root: None,
                    remote: Some("acme/er".into()),
                    pr_number: Some(7),
                    branch: None,
                    url: None,
                },
                created_at_ms: 5,
                read_at_ms: None,
                dedupe_key: "ci:7".into(),
            }],
            unread_count: 1,
            last_refresh_ms: 9,
        }),
        r#"{"kind":"inbox","items":[{"id":"i-1","kind":"ci_failed","category":"ci","severity":"warning","title":"CI failed","body":"lint","source":"github","target":{"projectId":"er","repoRoot":null,"remote":"acme/er","prNumber":7,"branch":null,"url":null},"createdAtMs":5,"readAtMs":null,"dedupeKey":"ci:7"}],"unreadCount":1,"lastRefreshMs":9}"#,
    )
}

#[test]
fn the_inbox_commands_are_tagged_by_kind() -> serde_json::Result<()> {
    assert_wire(
        &Command::MarkInboxItemRead { id: "i-1".into() },
        r#"{"kind":"mark_inbox_item_read","id":"i-1"}"#,
    )?;
    assert_wire(
        &Command::MarkInboxItemsRead {
            ids: vec!["i-1".into()],
        },
        r#"{"kind":"mark_inbox_items_read","ids":["i-1"]}"#,
    )?;
    assert_wire(
        &Command::ClearInboxItems {
            ids: vec!["i-1".into()],
        },
        r#"{"kind":"clear_inbox_items","ids":["i-1"]}"#,
    )?;
    assert_wire(
        &Command::OpenInboxItem {
            id: "i-1".into(),
            replace: false,
        },
        r#"{"kind":"open_inbox_item","id":"i-1","replace":false}"#,
    )?;
    assert_wire(
        &Command::PrefetchInboxItem { id: "i-1".into() },
        r#"{"kind":"prefetch_inbox_item","id":"i-1"}"#,
    )?;
    assert_wire(
        &Command::RefreshPrStatus {
            owner: "acme".into(),
            repo: "widgets".into(),
            number: 7,
        },
        r#"{"kind":"refresh_pr_status","owner":"acme","repo":"widgets","number":7}"#,
    )?;
    for (command, kind) in [
        (Command::MarkAllInboxRead, "mark_all_inbox_read"),
        (Command::ClearReadInboxItems, "clear_read_inbox_items"),
        (Command::RefreshNotifications, "refresh_notifications"),
        (Command::TestNativeNotification, "test_native_notification"),
    ] {
        assert_wire(&command, &format!(r#"{{"kind":"{kind}"}}"#))?;
    }
    Ok(())
}

#[test]
fn the_prs_resource_is_keyed_by_its_remote() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::Prs {
            remote: "acme/er".into(),
        },
        r#"{"kind":"prs","remote":"acme/er"}"#,
    )?;
    assert_wire(
        &Resource::Prs(Prs {
            rows: vec![PrRow {
                number: 7,
                title: "Fix".into(),
                head_ref: "fix".into(),
                base_ref: "main".into(),
                head_oid: "abc".into(),
                state: "OPEN".into(),
                is_draft: false,
                author: "me".into(),
                assignees: Vec::new(),
                reviewers: vec!["you".into()],
                checks_state: None,
                review_decision: Some("APPROVED".into()),
                merged_at: None,
                updated_at: "2026-01-01T00:00:00Z".into(),
                approved_by_me: false,
            }],
            fetched_at_ms: Some(1_000),
            projects: vec![ProjectPrs {
                project: "er".into(),
                mine: vec![7],
                to_review: Vec::new(),
                recently_merged: Vec::new(),
                saved: vec![7],
                recent: Vec::new(),
                dismissed: vec![3],
            }],
        }),
        r#"{"kind":"prs","rows":[{"number":7,"title":"Fix","headRef":"fix","baseRef":"main","headOid":"abc","state":"OPEN","isDraft":false,"author":"me","assignees":[],"reviewers":["you"],"checksState":null,"reviewDecision":"APPROVED","mergedAt":null,"updatedAt":"2026-01-01T00:00:00Z","approvedByMe":false}],"fetchedAtMs":1000,"projects":[{"project":"er","mine":[7],"toReview":[],"recentlyMerged":[],"saved":[7],"recent":[],"dismissed":[3]}]}"#,
    )?;
    assert_wire(
        &ResourceKey::AvailablePrs {
            project: "er".into(),
        },
        r#"{"kind":"available_prs","project":"er"}"#,
    )?;
    assert_wire(
        &Resource::AvailablePrs(AvailablePrs { prs: Vec::new() }),
        r#"{"kind":"available_prs","prs":[]}"#,
    )
}

#[test]
fn the_worktrees_resource_is_keyed_by_its_root() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::Worktrees {
            root: "/src/er".into(),
        },
        r#"{"kind":"worktrees","root":"/src/er"}"#,
    )?;
    assert_wire(
        &Resource::Worktrees(Worktrees {
            worktrees: vec![Worktree {
                path: "/src/er-7".into(),
                branch: "pr-7".into(),
                is_pr: true,
                pr_number: Some(7),
                is_merged: false,
                remote: Some("acme/er".into()),
            }],
        }),
        r#"{"kind":"worktrees","worktrees":[{"path":"/src/er-7","branch":"pr-7","isPr":true,"prNumber":7,"isMerged":false,"remote":"acme/er"}]}"#,
    )?;
    assert!(Worktree::decl(&Config::new()).contains("prNumber: number | null"));
    Ok(())
}

#[test]
fn the_pr_commands_are_tagged_by_kind() -> serde_json::Result<()> {
    assert_wire(&Command::RefreshPrList, r#"{"kind":"refresh_pr_list"}"#)?;
    assert_wire(
        &Command::RefreshProjectPrList {
            project: "a".into(),
        },
        r#"{"kind":"refresh_project_pr_list","project":"a"}"#,
    )?;
    assert_wire(
        &Command::SavePr {
            project: "a".into(),
            number: 7,
            title: None,
        },
        r#"{"kind":"save_pr","project":"a","number":7,"title":null}"#,
    )?;
    for (command, kind) in [
        (
            Command::DismissPr {
                project: "a".into(),
                number: 7,
            },
            "dismiss_pr",
        ),
        (
            Command::UndismissPr {
                project: "a".into(),
                number: 7,
            },
            "undismiss_pr",
        ),
        (
            Command::TrackPr {
                project: "a".into(),
                number: 7,
            },
            "track_pr",
        ),
        (
            Command::UntrackPr {
                project: "a".into(),
                number: 7,
            },
            "untrack_pr",
        ),
        (
            Command::UnsavePr {
                project: "a".into(),
                number: 7,
            },
            "unsave_pr",
        ),
    ] {
        let json = format!(r#"{{"kind":"{kind}","project":"a","number":7}}"#);
        assert_wire(&command, &json)?;
    }
    Ok(())
}

#[test]
fn the_projects_resource_carries_each_record_without_its_prs() -> serde_json::Result<()> {
    assert_wire(&ResourceKey::Projects, r#"{"kind":"projects"}"#)?;
    assert_wire(
        &Resource::Projects(Projects {
            projects: vec![Project {
                id: "er".into(),
                name: "easy-review".into(),
                root_path: "/src/er".into(),
                remote: Some("acme/er".into()),
                remote_only: false,
                auto_triage_max_diff_kb: 512,
                review_ignore_globs: vec!["*.lock".into()],
            }],
        }),
        r#"{"kind":"projects","projects":[{"id":"er","name":"easy-review","rootPath":"/src/er","remote":"acme/er","remoteOnly":false,"autoTriageMaxDiffKb":512,"reviewIgnoreGlobs":["*.lock"]}]}"#,
    )
}

#[test]
fn the_branches_resource_is_keyed_by_its_project() -> serde_json::Result<()> {
    let key = ResourceKey::Branches {
        project: "er".into(),
    };
    assert_wire(&key, r#"{"kind":"branches","project":"er"}"#)?;
    assert_wire(
        &Versioned {
            key,
            version: ResourceVersion(4),
            value: Resource::Branches(Branches {
                current_branch: "main".into(),
                local_branches: vec![Branch {
                    name: "feature".into(),
                    upstream: Some("origin/feature".into()),
                    is_merged: false,
                    worktree_path: Some("/src/er-feature".into()),
                    pr_number: Some(12),
                }],
                auto_branches: Vec::new(),
            }),
        },
        r#"{"key":{"kind":"branches","project":"er"},"version":4,"value":{"kind":"branches","currentBranch":"main","localBranches":[{"name":"feature","upstream":"origin/feature","isMerged":false,"worktreePath":"/src/er-feature","prNumber":12}],"autoBranches":[]}}"#,
    )
}

#[test]
fn the_available_branches_are_read_by_project() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::AvailableBranches {
            project: "er".into(),
        },
        r#"{"kind":"available_branches","project":"er"}"#,
    )?;
    assert_wire(
        &Resource::AvailableBranches(AvailableBranches {
            branches: vec!["spare".into()],
        }),
        r#"{"kind":"available_branches","branches":["spare"]}"#,
    )
}

#[test]
fn the_project_commands_are_tagged_by_kind() -> serde_json::Result<()> {
    assert_wire(
        &Command::ReorderProjects {
            ordered: vec!["b".into(), "a".into()],
        },
        r#"{"kind":"reorder_projects","ordered":["b","a"]}"#,
    )?;
    assert_wire(
        &Command::DeleteProject {
            project: "a".into(),
        },
        r#"{"kind":"delete_project","project":"a"}"#,
    )?;
    assert_wire(
        &Command::AddTrackedBranch {
            project: "a".into(),
            name: "feature".into(),
        },
        r#"{"kind":"add_tracked_branch","project":"a","name":"feature"}"#,
    )?;
    assert_wire(
        &Command::RemoveTrackedBranch {
            project: "a".into(),
            name: "feature".into(),
        },
        r#"{"kind":"remove_tracked_branch","project":"a","name":"feature"}"#,
    )?;
    assert_wire(
        &Command::PatchProjectReviewSettings {
            project: "a".into(),
            patch: ProjectReviewSettingsPatch {
                auto_triage_max_diff_kb: Some(256),
                review_ignore_glob_add: None,
                review_ignore_glob_remove: Some(1),
            },
        },
        r#"{"kind":"patch_project_review_settings","project":"a","patch":{"autoTriageMaxDiffKb":256,"reviewIgnoreGlobAdd":null,"reviewIgnoreGlobRemove":1}}"#,
    )?;
    let partial: ProjectReviewSettingsPatch =
        serde_json::from_str(r#"{"reviewIgnoreGlobAdd":"*.snap"}"#)?;
    assert_eq!(partial.review_ignore_glob_add.as_deref(), Some("*.snap"));
    Ok(())
}

#[test]
fn the_diff_resource_is_keyed_by_its_tab() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::Diff { tab: TabKey(3) },
        r#"{"kind":"diff","tab":3}"#,
    )?;
    let empty = Resource::Diff(Box::default());
    let json = serde_json::to_value(&empty)?;
    assert_eq!(json["kind"], "diff");
    assert_eq!(json["files"], serde_json::json!([]));
    assert_eq!(json["load_error"], serde_json::Value::Null);
    let cfg = Config::new();
    assert!(TabDiff::decl(&cfg).contains("total_count: number,"));
    assert!(ScopeStat::decl(&cfg).contains("files: number,"));
    Ok(())
}

#[test]
fn the_analytics_resource_is_keyed_by_its_remote() -> serde_json::Result<()> {
    use er_protocol::{
        AnalyticsFlow, CategoryDismissals, DepthReviewCount, Disposition, FindingDecisions,
        FlowReviewCount, KindStats, MemoryHelping, PartFindings, RepoAnalytics, TimeToDecide,
    };
    assert_wire(
        &ResourceKey::Analytics {
            remote: "acme/er".into(),
            window_days: None,
        },
        r#"{"kind":"analytics","remote":"acme/er"}"#,
    )?;
    assert_wire(
        &ResourceKey::Analytics {
            remote: "acme/er".into(),
            window_days: Some(30),
        },
        r#"{"kind":"analytics","remote":"acme/er","window_days":30}"#,
    )?;
    assert_wire(
        &Resource::Analytics(RepoAnalytics {
            reviews_by_flow: vec![FlowReviewCount {
                flow: AnalyticsFlow::Default,
                reviews: 2,
                findings: 3,
                kept: 1,
                dismissed: 1,
                median_ms: Some(10),
                wall_ms: None,
            }],
            reviews_by_depth: vec![DepthReviewCount {
                depth: er_protocol::ReviewDepth::Standard,
                reviews: 2,
            }],
            by_kind: vec![KindStats {
                category: "security".into(),
                raised: 3,
                kept: 1,
                dismissed: 1,
                top_reason: None,
                top_dismissal: Some(Disposition::DoesNotMatter),
            }],
            findings: FindingDecisions {
                kept: 1,
                dismissed_wrong: 2,
                dismissed_intentional: 3,
                dismissed_does_not_matter: 4,
            },
            time_to_decide: TimeToDecide {
                timed: 5,
                not_timed: 6,
                median_ms: Some(1000),
                p90_ms: None,
            },
            dismissed_by_category: vec![CategoryDismissals {
                category: "security".into(),
                dismissed: 2,
                decided: 3,
            }],
            unreadable_buckets: 1,
            memory_helping: MemoryHelping {
                proposals_kept: 2,
                proposals_rejected: 1,
                reviews_recorded: 4,
                reviews_with_memory: 3,
                reviews_with_out_of_date_doc: 1,
            },
            by_part: vec![PartFindings {
                part: "ledger-store".into(),
                label: "Ledger store".into(),
                prs: 2,
                findings: 5,
                kept: 3,
                dismissed: 1,
            }],
        }),
        r#"{"kind":"analytics","reviews_by_flow":[{"flow":"default","reviews":2,"findings":3,"kept":1,"dismissed":1,"median_ms":10,"wall_ms":null}],"reviews_by_depth":[{"depth":"standard","reviews":2}],"by_kind":[{"category":"security","raised":3,"kept":1,"dismissed":1,"top_reason":null,"top_dismissal":"does_not_matter"}],"findings":{"kept":1,"dismissed_wrong":2,"dismissed_intentional":3,"dismissed_does_not_matter":4},"time_to_decide":{"timed":5,"not_timed":6,"median_ms":1000,"p90_ms":null},"dismissed_by_category":[{"category":"security","dismissed":2,"decided":3}],"unreadable_buckets":1,"memory_helping":{"proposals_kept":2,"proposals_rejected":1,"reviews_recorded":4,"reviews_with_memory":3,"reviews_with_out_of_date_doc":1},"by_part":[{"part":"ledger-store","label":"Ledger store","prs":2,"findings":5,"kept":3,"dismissed":1}]}"#,
    )
}

#[test]
fn the_repo_setup_resource_and_commands_are_keyed_by_the_root() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::RepoSetup { root: "/r".into() },
        r#"{"kind":"repo_setup","root":"/r"}"#,
    )?;
    assert_wire(
        &Command::CheckRepoSetup {
            root: "/r".into(),
            fresh: true,
        },
        r#"{"kind":"check_repo_setup","root":"/r","fresh":true}"#,
    )?;
    assert_wire(
        &Command::StartRepoSetup {
            root: "/r".into(),
            commit: "0123456789ab".into(),
        },
        r#"{"kind":"start_repo_setup","root":"/r","commit":"0123456789ab"}"#,
    )?;
    for (command, kind) in [
        (
            Command::DismissRepoSetup { root: "/r".into() },
            "dismiss_repo_setup",
        ),
        (
            Command::AcceptRepoSetup { root: "/r".into() },
            "accept_repo_setup",
        ),
        (
            Command::ReadGithubFeedback { root: "/r".into() },
            "read_github_feedback",
        ),
    ] {
        assert_wire(&command, &format!(r#"{{"kind":"{kind}","root":"/r"}}"#))?;
    }
    let setup = er_protocol::RepoSetup {
        root: "/r".into(),
        status: er_protocol::RepoSetupStatus::NeverSetUp,
        offer: true,
        plan: Some(er_protocol::RepoSetupPlan {
            repo: "acme/er".into(),
            default_branch: "main".into(),
            commit: "0123456789ab".into(),
            agent_calls: 2,
            github_calls: 111,
            instruction_files: vec!["CLAUDE.md".into()],
            ..er_protocol::RepoSetupPlan::default()
        }),
        ..er_protocol::RepoSetup::default()
    };
    assert_wire(
        &Resource::RepoSetup(Box::new(setup.clone())),
        r#"{"kind":"repo_setup","root":"/r","status":"never_set_up","reason":null,"detail":null,"offer":true,"plan":{"repo":"acme/er","defaultBranch":"main","commit":"0123456789ab","agentCalls":2,"githubCalls":111,"instructionFiles":["CLAUDE.md"],"leftOut":[],"added":[],"changed":[],"removed":[],"unchanged":false},"taskId":null,"summary":null,"lastRun":null,"instructions":[],"settings":null}"#,
    )?;
    let configured = er_protocol::RepoSetup {
        settings: Some(er_protocol::RepoSetupSettings {
            stale_threshold_pct: 45,
            suggest_on_instruction_files: true,
            suggest_on_out_of_date_docs: false,
            suggest_on_flagged_docs: true,
            github_feedback_agent_pass: false,
        }),
        ..setup
    };
    let wire = serde_json::to_value(Resource::RepoSetup(Box::new(configured)))?;
    assert_eq!(
        wire["settings"],
        serde_json::json!({
            "staleThresholdPct": 45,
            "suggestOnInstructionFiles": true,
            "suggestOnOutOfDateDocs": false,
            "suggestOnFlaggedDocs": true,
            "githubFeedbackAgentPass": false,
        })
    );
    Ok(())
}

#[test]
fn the_memory_resource_is_keyed_by_its_remote() -> serde_json::Result<()> {
    use er_protocol::{
        Disposition, Memory, MemoryCounts, MemoryEvidenceItem, MemoryKind, MemoryProposedBy,
        MemoryRow, MemorySource, MemoryStatus,
    };
    assert_wire(
        &ResourceKey::Memory {
            remote: "acme/er".into(),
        },
        r#"{"kind":"memory","remote":"acme/er"}"#,
    )?;
    assert_wire(
        &Resource::Memory(Memory {
            repo: "acme/er".into(),
            entries: vec![MemoryRow {
                id: "m-1".into(),
                text: "Prefer early returns".into(),
                source: MemorySource::Learned,
                enabled: false,
                edited: true,
                sent: false,
                updated_at: "2026-12-19T10:00:00Z".into(),
                evidence: 3,
                status: MemoryStatus::Rejected,
                evidence_detail: Some(vec![MemoryEvidenceItem {
                    pr: Some(412),
                    repeat_key: "src/ledger.rs::lock".into(),
                    disposition: Disposition::DoesNotMatter,
                    recorded_at: "2026-12-18T10:00:00Z".into(),
                }]),
                proposed_by: Some(MemoryProposedBy {
                    flow: "deep".into(),
                    pr: Some(421),
                    votes_up: None,
                    votes_down: None,
                    prs: Vec::new(),
                }),
                from_contributor: Some(true),
                used_30d: Some(9),
                last_used: Some("2026-12-19T09:00:00Z".into()),
                scope: Some("src/ledger/**".into()),
                kind: Some(MemoryKind::Skip),
            }],
            not_sent: 1,
            counts: MemoryCounts {
                rejected: 1,
                ..MemoryCounts::default()
            },
            waiting_from_pr: 0,
        }),
        r#"{"kind":"memory","repo":"acme/er","entries":[{"id":"m-1","text":"Prefer early returns","source":"learned","enabled":false,"edited":true,"sent":false,"updatedAt":"2026-12-19T10:00:00Z","evidence":3,"status":"rejected","evidenceDetail":[{"pr":412,"repeatKey":"src/ledger.rs::lock","disposition":"does_not_matter","recordedAt":"2026-12-18T10:00:00Z"}],"proposedBy":{"flow":"deep","pr":421,"prs":[]},"fromContributor":true,"used30d":9,"lastUsed":"2026-12-19T09:00:00Z","scope":"src/ledger/**","kind":"skip"}],"notSent":1,"counts":{"waiting":0,"kept":0,"disabled":0,"rejected":1},"waitingFromPr":0}"#,
    )?;
    let cfg = Config::new();
    assert!(Memory::decl(&cfg).contains("notSent: number"));
    assert!(Memory::decl(&cfg).contains("waitingFromPr: number"));
    assert!(MemoryCounts::decl(&cfg).contains("rejected: number"));
    assert!(MemoryRow::decl(&cfg).contains("evidence: number"));
    assert!(MemoryRow::decl(&cfg).contains("used30d: number | null"));
    assert!(MemoryRow::decl(&cfg).contains("kind: MemoryKind | null"));
    Ok(())
}

#[test]
fn the_memory_commands_are_tagged_and_camel_cased() -> serde_json::Result<()> {
    use er_protocol::{Disposition, MemoryEdit, PaintedView};
    assert_wire(
        &Command::EditMemory {
            remote: "acme/er".into(),
            edit: MemoryEdit::SetEnabled {
                id: "m-1".into(),
                enabled: true,
            },
        },
        r#"{"kind":"edit_memory","remote":"acme/er","edit":{"kind":"set_enabled","id":"m-1","enabled":true}}"#,
    )?;
    assert_wire(
        &MemoryEdit::Add {
            text: "Prefer early returns".into(),
        },
        r#"{"kind":"add","text":"Prefer early returns"}"#,
    )?;
    let view = PaintedView {
        repo_root: "/r".into(),
        pr_number: None,
        branch: "main".into(),
        mode: "branch".into(),
    };
    let command = Command::DismissFindingAndRemember {
        tab: TabKey(2),
        view,
        finding_id: "f-1".into(),
        disposition: Disposition::Intentional,
        reason: "the ledger saturates".into(),
    };
    let json = serde_json::to_value(&command)?;
    assert_eq!(json["kind"], "dismiss_finding_and_remember");
    assert_eq!(json["findingId"], "f-1");
    assert_eq!(json["disposition"], "intentional");
    assert_eq!(json["reason"], "the ledger saturates");
    Ok(())
}

#[test]
fn a_browser_view_without_the_isolation_flag_reads_as_not_isolated() {
    let view: Result<BrowserView, _> = serde_json::from_str(
        r#"{"url":"http://localhost:5173","layout":"split","split_ratio":0.5,"annotate_mode":false,"show_tooltips":true,"nav":{"generation":0,"navigation":0,"document":0,"requested_url":null,"committed_url":null,"title":null,"loading":false,"can_go_back":false,"can_go_forward":false,"failure":null,"opened_externally":null,"popups_opened":0}}"#,
    );
    assert!(view.is_ok_and(|view| !view.annotation_input_isolated));
}

#[test]
fn the_repo_home_keys_are_keyed_by_remote_and_root() -> serde_json::Result<()> {
    assert_wire(
        &ResourceKey::Knowledge {
            remote: "northwind/ledger".into(),
            root: "/r".into(),
        },
        r#"{"kind":"knowledge","remote":"northwind/ledger","root":"/r"}"#,
    )?;
    assert_wire(
        &ResourceKey::Activity {
            remote: "northwind/ledger".into(),
        },
        r#"{"kind":"activity","remote":"northwind/ledger"}"#,
    )?;
    assert_wire(
        &ResourceKey::ArchMap {
            remote: "northwind/ledger".into(),
            root: "/r".into(),
        },
        r#"{"kind":"arch_map","remote":"northwind/ledger","root":"/r"}"#,
    )?;
    assert_wire(
        &ResourceKey::ArchOverlay {
            remote: "northwind/ledger".into(),
            root: "/r".into(),
            pr: 12,
        },
        r#"{"kind":"arch_overlay","remote":"northwind/ledger","root":"/r","pr":12}"#,
    )?;
    assert_wire(
        &ResourceKey::ArchFiles {
            remote: "northwind/ledger".into(),
            root: "/r".into(),
            query: "refund".into(),
        },
        r#"{"kind":"arch_files","remote":"northwind/ledger","root":"/r","query":"refund"}"#,
    )?;
    assert_wire(
        &ResourceKey::ArchPart {
            remote: "northwind/ledger".into(),
            root: "/r".into(),
            part: "ledger-core".into(),
        },
        r#"{"kind":"arch_part","remote":"northwind/ledger","root":"/r","part":"ledger-core"}"#,
    )?;
    assert_wire(
        &ResourceKey::RepoFindings {
            remote: "northwind/ledger".into(),
        },
        r#"{"kind":"repo_findings","remote":"northwind/ledger"}"#,
    )?;
    assert_wire(
        &ResourceKey::RepoHead { root: "/r".into() },
        r#"{"kind":"repo_head","root":"/r"}"#,
    )
}

#[test]
fn the_empty_repo_home_resources_are_tagged_by_their_key() -> serde_json::Result<()> {
    use er_protocol::{
        Activity, ArchFiles, ArchInside, ArchMap, ArchOverlay, Knowledge, RepoFindings, RepoHead,
    };
    assert_wire(
        &Resource::Knowledge(Box::<Knowledge>::default()),
        r#"{"kind":"knowledge","repo":"","docs":[],"pending":[],"staleThresholdPct":0,"head":null,"damaged":false}"#,
    )?;
    assert_wire(
        &Resource::Activity(Box::<Activity>::default()),
        r#"{"kind":"activity","repo":"","entries":[],"byArea":[],"byTrigger":[],"damaged":false,"hasOlder":false}"#,
    )?;
    assert_wire(
        &Resource::ArchMap(Box::<ArchMap>::default()),
        r#"{"kind":"arch_map","repo":"","root":"","commit":null,"runtime":"unknown","extracting":false,"error":null,"parts":[],"edges":[],"findings":[],"prs":[],"release":null,"compare":null,"layersDeclared":false,"ports":[]}"#,
    )?;
    assert_wire(
        &Resource::ArchOverlay(Box::<ArchOverlay>::default()),
        r#"{"kind":"arch_overlay","repo":"","root":"","pr":0,"available":false,"unavailableReason":null,"extracting":false,"error":null,"head":null,"mergeBase":null,"touched":[],"importing":[],"newEdges":[],"newBypasses":[],"change":null,"changed":[],"unowned":[],"unownedMore":0,"mapCommit":null,"mapBehind":null}"#,
    )?;
    assert_wire(
        &Resource::ArchFiles(ArchFiles::default()),
        r#"{"kind":"arch_files","query":"","files":[],"more":false}"#,
    )?;
    assert_wire(
        &Resource::ArchPart(Box::<ArchInside>::default()),
        r#"{"kind":"arch_part","repo":"","root":"","part":"","commit":null,"error":null,"folder":"","parts":[],"doors":[],"edges":[]}"#,
    )?;
    assert_wire(
        &Resource::RepoFindings(RepoFindings::default()),
        r#"{"kind":"repo_findings","repo":"","findings":[]}"#,
    )?;
    assert_wire(
        &Resource::RepoHead(RepoHead::default()),
        r#"{"kind":"repo_head","root":"","branch":null,"sha":null}"#,
    )
}

#[test]
fn a_knowledge_row_carries_its_freshness_and_last_flag_camel_cased() -> serde_json::Result<()> {
    use er_protocol::{
        Freshness, KnowledgeChangedFile, KnowledgeEdit, KnowledgeFlag, KnowledgeRow,
        KnowledgeSource,
    };
    assert_wire(
        &KnowledgeRow {
            id: "storage-layer".into(),
            title: "Storage layer".into(),
            body: "ledger-store owns every write.".into(),
            routes: vec!["crates/ledger-store/**".into()],
            part: Some("ledger-store".into()),
            commit: Some("9c1e0d2".into()),
            checked_at: None,
            source: KnowledgeSource::Setup,
            edited: false,
            follows_part: true,
            freshness: Freshness::OutOfDate,
            changed_pct: 41,
            approximate: false,
            unknown_reason: None,
            new_files: vec!["migrations/0004.sql".into()],
            most_changed: vec![KnowledgeChangedFile {
                path: "entries.rs".into(),
                lines: 80,
            }],
            last_flag: Some(KnowledgeFlag {
                pending_id: "p-1".into(),
                reason: "The Tables section names ledger_entries_v1".into(),
                pr: Some(419),
                run: None,
                created_at: "2026-12-20T10:00:00Z".into(),
            }),
            commits_since: Some(6),
        },
        r#"{"id":"storage-layer","title":"Storage layer","body":"ledger-store owns every write.","routes":["crates/ledger-store/**"],"part":"ledger-store","commit":"9c1e0d2","checkedAt":null,"source":"setup","edited":false,"followsPart":true,"freshness":"out_of_date","changedPct":41,"approximate":false,"unknownReason":null,"newFiles":["migrations/0004.sql"],"mostChanged":[{"path":"entries.rs","lines":80}],"lastFlag":{"pendingId":"p-1","reason":"The Tables section names ledger_entries_v1","pr":419,"run":null,"createdAt":"2026-12-20T10:00:00Z"},"commitsSince":6}"#,
    )?;
    assert_wire(
        &KnowledgeEdit::SetThreshold { pct: 45 },
        r#"{"kind":"set_threshold","pct":45}"#,
    )
}

#[test]
fn the_repo_home_commands_are_tagged_and_camel_cased() -> serde_json::Result<()> {
    use er_protocol::{KnowledgeEdit, MemoryProposalAction, RepoSetupSettingsPatch};
    assert_wire(
        &Command::KnowledgeEdit {
            remote: "northwind/ledger".into(),
            edit: KnowledgeEdit::KeepEdited {
                pending_id: "p-1".into(),
                body: "Ledger entries are append-only.".into(),
            },
        },
        r#"{"kind":"knowledge_edit","remote":"northwind/ledger","edit":{"kind":"keep_edited","pendingId":"p-1","body":"Ledger entries are append-only."}}"#,
    )?;
    assert_wire(
        &Command::ActivityPage {
            remote: "northwind/ledger".into(),
            before_id: "a-9".into(),
        },
        r#"{"kind":"activity_page","remote":"northwind/ledger","beforeId":"a-9"}"#,
    )?;
    assert_wire(
        &Command::MemoryProposal {
            remote: "northwind/ledger".into(),
            action: MemoryProposalAction::KeepAllOwn,
        },
        r#"{"kind":"memory_proposal","remote":"northwind/ledger","action":{"kind":"keep_all_own"}}"#,
    )?;
    assert_wire(
        &Command::CompareArch {
            root: "/r".into(),
            other_ref: "origin/release/v1.0.0".into(),
        },
        r#"{"kind":"compare_arch","root":"/r","otherRef":"origin/release/v1.0.0"}"#,
    )?;
    assert_wire(
        &Command::MarkArchException {
            root: "/r".into(),
            from: "mobile".into(),
            to: "x-svc-stripe".into(),
        },
        r#"{"kind":"mark_arch_exception","root":"/r","from":"mobile","to":"x-svc-stripe"}"#,
    )?;
    assert_wire(
        &Command::RefreshKnowledge {
            remote: "northwind/ledger".into(),
            root: "/r".into(),
            doc_ids: vec!["d-1".into()],
        },
        r#"{"kind":"refresh_knowledge","remote":"northwind/ledger","root":"/r","docIds":["d-1"]}"#,
    )?;
    assert_wire(
        &Command::SetRepoSetupSettings {
            remote: "northwind/ledger".into(),
            settings: RepoSetupSettingsPatch {
                stale_threshold_pct: Some(40),
                ..RepoSetupSettingsPatch::default()
            },
        },
        r#"{"kind":"set_repo_setup_settings","remote":"northwind/ledger","settings":{"staleThresholdPct":40,"suggestOnInstructionFiles":null,"suggestOnOutOfDateDocs":null,"suggestOnFlaggedDocs":null,"githubFeedbackAgentPass":null}}"#,
    )
}

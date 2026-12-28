use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use er_git::CliGit;
use er_store::kinds::arch_map::load_arch_map;
use serde_json::Value;

use super::*;
use crate::arch::tests::{fake_node, git, real_runtimes, write, World};
use crate::arch::TIMEOUT;

const REMOTE: &str = "northwind/ledger";
const DECLARED: &str = include_str!("../../../../er-core/src/arch/fixtures/declared.er-arch.json");
const CHANGE: &str = include_str!("../../../../er-core/src/arch/fixtures/change.er-arch.json");
const WAIT: Duration = Duration::from_secs(60);

fn ends(edges: &[wire::ArchEdge]) -> Vec<(&str, &str, u64)> {
    edges
        .iter()
        .map(|edge| (edge.from.as_str(), edge.to.as_str(), edge.references))
        .collect()
}

fn ledger_writes() -> wire::ArchEdge {
    wire::ArchEdge {
        from: "ledger".into(),
        to: "x-disk".into(),
        references: 1,
        direction: Some(wire::ArchDirection::Skip),
        allowed: false,
        sites: vec![wire::ArchSite {
            path: "src/ledger/post.ts".into(),
            line: 6,
        }],
    }
}

fn commit_of(json: &str) -> String {
    let map: Value = serde_json::from_str(json).unwrap();
    map["repo"]["commit"].as_str().unwrap().to_string()
}

fn waker() -> (Wake, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let wake: Wake = Arc::new(move || {
        let _ = tx.lock().unwrap().send(());
    });
    (wake, rx)
}

fn no_runtime(world: &World) -> ArchRunner {
    ArchRunner::with(
        world.path("tools"),
        std::env::join_paths([world.path("empty-bin")]).unwrap(),
        er_agent::script_run::ScriptLimits {
            timeout: TIMEOUT,
            max_output: crate::arch::MAX_LOG_BYTES,
        },
    )
}

fn key(root: &str, pr: u64) -> OverlayKey {
    (REMOTE.to_string(), root.to_string(), pr)
}

#[test]
fn the_map_holds_parts_by_layer_edges_findings_and_doc_state() {
    let world = World::new();
    import_arch(&world.store, REMOTE, DECLARED).unwrap();
    let docs = [PartDoc {
        part: "ledger".into(),
        doc_id: "d-1".into(),
        freshness: wire::Freshness::Aging,
        commits_since: Some(4),
    }];

    let map = map_in(&world.store, REMOTE, "/ledger", &docs);

    assert_eq!(map.commit, Some(commit_of(DECLARED)));
    assert_eq!(map.error, None);
    assert_eq!(map.parts.first().map(|p| p.layer.as_str()), Some("Front"));
    assert_eq!(map.parts.last().map(|p| p.layer.as_str()), Some("Core"));
    let ledger = map.parts.iter().find(|p| p.id == "ledger").unwrap();
    assert_eq!(ledger.doc_id.as_deref(), Some("d-1"));
    assert_eq!(ledger.doc_freshness, Some(wire::Freshness::Aging));
    assert_eq!(ledger.doc_commits_since, Some(4));
    assert!(ledger.files > 0);
    assert!(!ledger.paths.is_empty());
    let ranks: Vec<u64> = map.parts.iter().map(|p| p.rank).collect();
    assert!(ranks.windows(2).all(|pair| pair[0] <= pair[1]), "{ranks:?}");
    assert_eq!(map.parts.first().map(|p| p.rank), Some(0));
    assert!(map
        .ports
        .iter()
        .any(|port| port.system == "x-disk" && port.part == "store"));
    assert!(map
        .systems
        .as_deref()
        .unwrap_or_default()
        .contains(&wire::ArchSystem {
            id: "x-svc-stripe".into(),
            name: "Stripe".into(),
        }));
    assert!(map
        .parts
        .iter()
        .filter(|p| p.id != "ledger")
        .all(|p| p.doc_id.is_none()));
    assert!(map
        .edges
        .iter()
        .any(|e| e.from == "ledger" && e.references > 0));
    let kinds: BTreeSet<String> = map
        .findings
        .iter()
        .map(|f| format!("{:?}/{}", f.kind, f.check_first))
        .collect();
    for kind in [
        "Layering/false",
        "CentralPart/false",
        "PortBypass/false",
        "UnreferencedFolder/false",
        "UnreferencedFolder/true",
    ] {
        assert!(kinds.contains(kind), "{kind} in {kinds:?}");
    }
    let central = map
        .findings
        .iter()
        .find(|f| f.kind == wire::ArchFindingKind::CentralPart)
        .unwrap();
    assert_eq!(central.parts, ["ledger"]);
    assert!(
        central.summary.starts_with("Reaches "),
        "{}",
        central.summary
    );
    let bypass = map
        .findings
        .iter()
        .find(|f| f.kind == wire::ArchFindingKind::PortBypass)
        .unwrap();
    let call = bypass.edge.as_ref().unwrap();
    assert_eq!(call.from, bypass.parts[0]);
    assert_eq!(bypass.port.as_deref(), Some(bypass.parts[1].as_str()));
    assert!(bypass.declared);
    assert!(map
        .edges
        .iter()
        .any(|e| e.from == call.from && e.to == call.to && !e.sites.is_empty()));
    let layering = map
        .findings
        .iter()
        .find(|f| f.kind == wire::ArchFindingKind::Layering)
        .unwrap();
    assert!(layering.declared && map.layers_declared);
    assert!(
        layering.summary.contains(" go up a layer")
            || layering.summary.contains(" goes up a layer"),
        "{}",
        layering.summary
    );
    assert!(!central.declared);
}

#[test]
fn the_layers_finding_counts_what_goes_up_and_says_none_when_nothing_does() {
    assert_eq!(upward_text(0), "none go up a layer");
    assert_eq!(upward_text(1), "1 goes up a layer");
    assert_eq!(upward_text(6), "6 go up a layer");
    assert_eq!(sideways_text(0.0), "none go sideways");
    assert_eq!(sideways_text(0.004), "under 1% go sideways");
    assert_eq!(sideways_text(0.04), "4% go sideways");
}

#[test]
fn a_repo_with_no_map_reads_empty_and_a_bad_remote_says_why() {
    let world = World::new();
    let empty = map_in(&world.store, REMOTE, "/ledger", &[]);
    assert_eq!(empty.commit, None);
    assert!(empty.parts.is_empty() && empty.error.is_none());
    let bad = map_in(&world.store, "not a repo", "/ledger", &[]);
    assert!(bad.error.is_some());
}

#[test]
fn a_file_search_names_the_part_each_file_is_in() {
    let world = World::new();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    assert_eq!(resources.file_hits(REMOTE, 1, "clock").files, []);
    resources.import(&world.store, REMOTE, DECLARED).unwrap();

    let found = resources.file_hits(REMOTE, 1, "clock");

    assert_eq!(found.query, "clock");
    assert_eq!(
        found.files,
        [wire::ArchFileHit {
            path: "src/core/clock.ts".into(),
            part: "core".into(),
        }]
    );
    assert!(!found.more);
}

#[test]
fn a_file_search_reads_the_stored_map_once_per_stored_version() {
    let world = World::new();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    assert_eq!(resources.file_hits(REMOTE, 1, "clock").files, []);
    import_arch(&world.store, REMOTE, DECLARED).unwrap();

    assert_eq!(resources.file_hits(REMOTE, 1, "clock").files, []);
    assert_eq!(resources.file_hits(REMOTE, 2, "clock").files.len(), 1);
    assert_eq!(resources.file_hits(REMOTE, 2, "post").files.len(), 1);
    assert_eq!(resources.file_hits("northwind/other", 2, "clock").files, []);
}

#[test]
fn the_parts_held_are_the_last_ones_opened() {
    let world = World::new();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    let part = |n: usize| format!("part-{n}");
    for n in 0..MAX_HELD_PARTS + 2 {
        resources.hold_part(REMOTE, "/ledger", &part(n));
    }
    resources.hold_part(REMOTE, "/ledger", &part(4));

    let held: Vec<String> = resources
        .held_parts()
        .into_iter()
        .map(|(.., part)| part)
        .collect();

    assert_eq!(held.len(), MAX_HELD_PARTS);
    assert_eq!(held[0], part(4));
    assert_eq!(held[1], part(MAX_HELD_PARTS + 1));
    assert!(!held.contains(&part(0)) && !held.contains(&part(1)));
    assert_eq!(held.iter().filter(|held| **held == part(4)).count(), 1);
}

#[test]
fn an_overlay_reads_the_touched_and_importing_parts_from_a_change_block() {
    let at = OverlayAt {
        head: commit_of(CHANGE),
        merge_base: "a".repeat(40),
        model: EMPTY_MODEL.to_vec(),
    };

    let overlay = overlay_of(CHANGE, &at).unwrap();

    assert!(overlay.available);
    assert_eq!(overlay.touched, ["core", "ledger"]);
    assert_eq!(overlay.importing, ["store", "web"]);
    assert_eq!(overlay.new_edges, [ledger_writes()]);
    assert_eq!(overlay.new_bypasses, [ledger_writes()]);
    let other = OverlayAt {
        head: "b".repeat(40),
        ..at
    };
    assert!(overlay_of(CHANGE, &other).is_err());
}

fn ledger(world: &World) -> (PathBuf, String) {
    let root = world.path("ledger");
    git(&root, &["init", "-q", "-b", "main"]);
    write(
        &root,
        "package.json",
        r#"{"name":"ledger","main":"src/web/main.ts"}"#,
    );
    write(
        &root,
        "architecture.json",
        r#"{"layers":["Front","Service","Adapters","Core"],"parts":[
            {"id":"web","layer":"Front","paths":["src/web/**"]},
            {"id":"ledger","layer":"Service","paths":["src/ledger/**"]},
            {"id":"store","layer":"Adapters","paths":["src/store/**"]},
            {"id":"core","layer":"Core","paths":["src/core/**"]}],
          "rules":{"ports":{"disk":"store"}}}"#,
    );
    write(
        &root,
        "src/web/main.ts",
        "import { post } from '../ledger/post';\nexport function main() {\n  return post();\n}\n",
    );
    write(
        &root,
        "src/ledger/post.ts",
        "import { save } from '../store/save';\nimport { money } from '../core/money';\nexport function post() {\n  return save() + money();\n}\n",
    );
    write(
        &root,
        "src/store/save.ts",
        "import { money } from '../core/money';\nimport fs from 'node:fs';\nexport function save() {\n  fs.writeFileSync('db', String(money())); return 1;\n}\n",
    );
    write(
        &root,
        "src/core/money.ts",
        "export function money() {\n  return 1;\n}\n",
    );
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "ledger"]);
    git(&root, &["checkout", "-q", "-b", "pr"]);
    write(
        &root,
        "src/ledger/post.ts",
        "import { save } from '../store/save';\nimport { money } from '../core/money';\nimport { clock } from '../core/clock';\nimport fs from 'node:fs';\nexport function post() {\n  fs.writeFileSync('post.log', ''); return save() + money() + clock();\n}\n",
    );
    write(
        &root,
        "src/core/clock.ts",
        "export function clock() {\n  return 1;\n}\n",
    );
    write(
        &root,
        "architecture.json",
        r#"{"layers":["All"],"parts":[{"id":"all","layer":"All","paths":["src/**"]}]}"#,
    );
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "post writes its own log"]);
    let head = git(&root, &["rev-parse", "HEAD"]);
    git(&root, &["checkout", "-q", "main"]);
    (root, head)
}

fn tip(head: &str) -> Option<PrTip<'_>> {
    Some(PrTip {
        head_oid: head,
        base_ref: "main",
    })
}

#[test]
fn a_head_that_does_not_resolve_here_is_unavailable_and_not_an_error() {
    let world = World::new();
    let (root, head) = ledger(&world);
    let root = root.to_string_lossy().into_owned();
    let missing = "f".repeat(40);

    assert_eq!(
        overlay_target(&CliGit, &root, tip(&missing)),
        Err(FETCH_IT.to_string())
    );
    assert_eq!(
        overlay_target(&CliGit, &root, None),
        Err(NOT_LISTED.to_string())
    );
    assert_eq!(
        overlay_target(&CliGit, &root, tip("main")),
        Err(FETCH_IT.to_string())
    );
    let bad_base = overlay_target(
        &CliGit,
        &root,
        Some(PrTip {
            head_oid: &head,
            base_ref: "--upload-pack=x",
        }),
    );
    assert!(bad_base.unwrap_err().starts_with("The base branch"));

    let bin = world.path("bin");
    let marker = world.dir.path().join("node.ran");
    fake_node(&bin, &format!("echo ran > '{}'", marker.display()));
    let resources = Arc::new(ArchResources::in_store(
        world.runner(&bin, TIMEOUT),
        world.store.clone(),
    ));
    let (wake, _rx) = waker();
    let target = overlay_target(&CliGit, &root, tip(&missing));
    let (version, overlay) = resources.overlay(
        Arc::new(CliGit),
        &key(&root, 7),
        target.clone(),
        wake.clone(),
    );
    assert!(!overlay.available && !overlay.extracting);
    assert_eq!(overlay.unavailable_reason.as_deref(), Some(FETCH_IT));
    assert_eq!(overlay.error, None);
    let (again, _) = resources.overlay(Arc::new(CliGit), &key(&root, 7), target.clone(), wake);
    assert_eq!(again, version);
    assert_eq!(
        resources.overlay_version(&key(&root, 7), &point_of(&target)),
        version
    );
    std::thread::sleep(Duration::from_millis(300));
    assert!(!marker.exists(), "an unavailable head started an extract");
}

fn fork_commit(world: &World, root: &Path) -> String {
    let fork = world.path("fork");
    git(
        world.dir.path(),
        &[
            "clone",
            "-q",
            &root.to_string_lossy(),
            &fork.to_string_lossy(),
        ],
    );
    git(&fork, &["checkout", "-q", "pr"]);
    write(&fork, "src/core/clock.ts", "export const clock = 2;\n");
    git(&fork, &["commit", "-q", "-am", "clock two"]);
    git(&fork, &["rev-parse", "HEAD"])
}

fn owned(head: &str) -> PrTipOwned {
    PrTipOwned {
        head_oid: head.into(),
        base_ref: "main".into(),
    }
}

fn watched_version(resources: &ArchResources, root: &str, head: &str) -> u64 {
    resources
        .watch_overlays(&CliGit, |_| Some(owned(head)))
        .into_iter()
        .find(|(held, _)| *held == key(root, 7))
        .map(|(_, version)| version)
        .unwrap()
}

#[test]
fn a_head_that_becomes_local_or_moves_moves_the_watched_version_with_no_fetch() {
    let world = World::new();
    let (root, head) = ledger(&world);
    let fetched = fork_commit(&world, &root);
    let root_text = root.to_string_lossy().into_owned();
    let resources = Arc::new(ArchResources::in_store(
        no_runtime(&world),
        world.store.clone(),
    ));
    let (wake, _rx) = waker();
    let target = overlay_target(&CliGit, &root_text, tip(&fetched));
    assert_eq!(target, Err(FETCH_IT.to_string()));
    assert_eq!(
        resources.heads_here(&CliGit, &root_text, &[&fetched, &head]),
        [false, true]
    );
    let (fetched_version, _) =
        resources.overlay(Arc::new(CliGit), &key(&root_text, 7), target, wake);
    let missing = watched_version(&resources, &root_text, &fetched);
    assert_eq!(missing, fetched_version);
    assert_eq!(watched_version(&resources, &root_text, &fetched), missing);

    let fork = world.path("fork");
    git(
        &root,
        &[
            "fetch",
            "-q",
            &fork.to_string_lossy(),
            "pr:refs/er/pr/7/head",
        ],
    );

    let local = watched_version(&resources, &root_text, &fetched);
    assert!(local > missing);
    assert_eq!(
        resources.heads_here(&CliGit, &root_text, &[&fetched, &head]),
        [true, true]
    );
    let moved = watched_version(&resources, &root_text, &head);
    assert!(moved > local);
    assert_eq!(watched_version(&resources, &root_text, &head), moved);
}

#[test]
fn the_pr_choices_move_the_map_version_only_when_they_change() {
    let world = World::new();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    let first = resources.see_choices(REMOTE, vec![(7, false)]);
    assert_eq!(resources.see_choices(REMOTE, vec![(7, false)]), first);
    assert!(resources.see_choices(REMOTE, vec![(7, true)]) > first);
}

#[cfg(unix)]
#[test]
fn a_failed_overlay_is_kept_until_the_next_map_run_then_retried() {
    let world = World::new();
    let (root, head) = ledger(&world);
    let root = root.to_string_lossy().into_owned();
    let bin = world.path("bin");
    fake_node(&bin, "echo broken >&2; exit 3");
    let resources = Arc::new(ArchResources::in_store(
        world.runner(&bin, TIMEOUT),
        world.store.clone(),
    ));
    let (wake, rx) = waker();
    let target = overlay_target(&CliGit, &root, tip(&head));
    resources.overlay(
        Arc::new(CliGit),
        &key(&root, 7),
        target.clone(),
        wake.clone(),
    );
    rx.recv_timeout(WAIT).unwrap();

    let (failed, overlay) = resources.overlay(
        Arc::new(CliGit),
        &key(&root, 7),
        target.clone(),
        wake.clone(),
    );
    assert!(overlay.error.is_some() && !overlay.extracting);
    let (still, _) = resources.overlay(
        Arc::new(CliGit),
        &key(&root, 7),
        target.clone(),
        wake.clone(),
    );
    assert_eq!(still, failed);
    assert!(rx.try_recv().is_err());

    resources.import(&world.store, REMOTE, DECLARED).unwrap();
    let retried = watched_version(&resources, &root, &head);
    assert!(retried > failed);
    let (_, again) = resources.overlay(Arc::new(CliGit), &key(&root, 7), target, wake);
    assert!(again.extracting && again.error.is_none());
    rx.recv_timeout(WAIT).unwrap();
}

#[cfg(unix)]
#[test]
fn a_moved_overlay_point_waits_for_the_running_extract_and_runs_once() {
    let world = World::new();
    let (root, head) = ledger(&world);
    let root = root.to_string_lossy().into_owned();
    let bin = world.path("bin");
    let log = world.path("runs").join("revs");
    fake_node(
        &bin,
        &format!(
            "rev=\"\"; p=\"\"; for a in \"$@\"; do [ \"$p\" = \"--rev\" ] && rev=\"$a\"; p=\"$a\"; done\n\
             echo \"$rev\" >> '{}'; sleep 0.5; echo broken >&2; exit 3",
            log.display()
        ),
    );
    let resources = Arc::new(ArchResources::in_store(
        world.runner(&bin, TIMEOUT),
        world.store.clone(),
    ));
    let (wake, rx) = waker();
    let first = overlay_target(&CliGit, &root, tip(&head)).unwrap();
    let moved = OverlayAt {
        head: "b".repeat(40),
        ..first.clone()
    };

    resources.overlay(
        Arc::new(CliGit),
        &key(&root, 7),
        Ok(first.clone()),
        wake.clone(),
    );
    for _ in 0..3 {
        let (_, waiting) = resources.overlay(
            Arc::new(CliGit),
            &key(&root, 7),
            Ok(moved.clone()),
            wake.clone(),
        );
        assert!(waiting.extracting);
    }
    rx.recv_timeout(WAIT).unwrap();
    rx.recv_timeout(WAIT).unwrap();

    let (_, overlay) = resources.overlay(Arc::new(CliGit), &key(&root, 7), Ok(moved.clone()), wake);
    assert!(overlay.error.is_some() && !overlay.extracting);
    assert_eq!(overlay.head, Some(moved.head.clone()));
    let runs = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        runs.lines()
            .filter(|rev| *rev != first.merge_base)
            .collect::<Vec<_>>(),
        [&first.head, &moved.head]
    );
    assert!(rx.try_recv().is_err());
}

#[cfg(unix)]
#[test]
fn a_build_that_panics_records_an_error_and_runs_the_queued_point() {
    let world = World::new();
    let (root, _) = ledger(&world);
    let root = root.to_string_lossy().into_owned();
    write(&world.path("fixtures"), "change.json", CHANGE);
    let bin = world.path("bin");
    fake_node(
        &bin,
        &format!(
            "sleep 0.3; cp '{}' \"$out\"",
            world.path("fixtures").join("change.json").display()
        ),
    );
    let resources = Arc::new(ArchResources::in_store(
        world.runner(&bin, TIMEOUT),
        world.store.clone(),
    ));
    let git: Arc<dyn er_git::Git> =
        Arc::new(er_git::FakeGit::default().with_diff_numstat_hook(|| panic!("numstat broke")));
    let (wake, rx) = waker();
    let first = OverlayAt {
        head: commit_of(CHANGE),
        merge_base: "a".repeat(40),
        model: b"{}".to_vec(),
    };
    let moved = OverlayAt {
        merge_base: "b".repeat(40),
        ..first.clone()
    };

    resources.overlay(Arc::clone(&git), &key(&root, 7), Ok(first), wake.clone());
    let (_, waiting) = resources.overlay(
        Arc::clone(&git),
        &key(&root, 7),
        Ok(moved.clone()),
        wake.clone(),
    );
    assert!(waiting.extracting);
    rx.recv_timeout(WAIT).unwrap();
    rx.recv_timeout(WAIT).unwrap();

    let (_, overlay) = resources.overlay(git, &key(&root, 7), Ok(moved.clone()), wake);
    assert!(!overlay.extracting);
    assert_eq!(overlay.error.as_deref(), Some(BUILD_PANICKED));
    assert_eq!(overlay.merge_base, Some(moved.merge_base));
    assert!(rx.try_recv().is_err());
}

#[cfg(unix)]
#[test]
fn an_unavailable_point_drops_the_extract_queued_behind_the_running_one() {
    let world = World::new();
    let (root, head) = ledger(&world);
    let root = root.to_string_lossy().into_owned();
    let bin = world.path("bin");
    let log = world.path("runs").join("revs");
    fake_node(
        &bin,
        &format!(
            "rev=\"\"; p=\"\"; for a in \"$@\"; do [ \"$p\" = \"--rev\" ] && rev=\"$a\"; p=\"$a\"; done\n\
             echo \"$rev\" >> '{}'; sleep 0.5; echo broken >&2; exit 3",
            log.display()
        ),
    );
    let resources = Arc::new(ArchResources::in_store(
        world.runner(&bin, TIMEOUT),
        world.store.clone(),
    ));
    let (wake, rx) = waker();
    let first = overlay_target(&CliGit, &root, tip(&head)).unwrap();
    let moved = OverlayAt {
        head: "b".repeat(40),
        ..first.clone()
    };

    resources.overlay(
        Arc::new(CliGit),
        &key(&root, 7),
        Ok(first.clone()),
        wake.clone(),
    );
    resources.overlay(Arc::new(CliGit), &key(&root, 7), Ok(moved), wake.clone());
    let (_, gone) = resources.overlay(
        Arc::new(CliGit),
        &key(&root, 7),
        Err("no PR head".into()),
        wake.clone(),
    );
    assert_eq!(gone.unavailable_reason.as_deref(), Some("no PR head"));
    rx.recv_timeout(WAIT).unwrap();

    assert!(rx.recv_timeout(Duration::from_secs(2)).is_err());
    let runs = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        runs.lines()
            .filter(|rev| *rev != first.merge_base)
            .collect::<Vec<_>>(),
        [&first.head]
    );
}

#[test]
fn an_extract_with_no_change_block_changes_no_part_unless_the_base_failed() {
    let at = OverlayAt {
        head: commit_of(DECLARED),
        merge_base: "a".repeat(40),
        model: EMPTY_MODEL.to_vec(),
    };
    let quiet = overlay_of(DECLARED, &at).unwrap();
    assert!(quiet.available && quiet.touched.is_empty() && quiet.new_edges.is_empty());

    let mut warned: Value = serde_json::from_str(DECLARED).unwrap();
    warned["warnings"] = serde_json::json!(["--base main: not a commit this repository knows."]);
    let error = overlay_of(&warned.to_string(), &at).unwrap_err();
    assert!(error.starts_with("No change was computed"), "{error}");
    assert!(error.contains("--base main"), "{error}");
}

#[test]
fn a_change_compares_the_head_with_its_base_and_names_what_no_part_covers() {
    let at = OverlayAt {
        head: commit_of(CHANGE),
        merge_base: "a".repeat(40),
        model: EMPTY_MODEL.to_vec(),
    };
    let (head, overlay) = read_overlay(CHANGE, &at).unwrap();
    assert!(overlay
        .changed
        .iter()
        .any(|part| part.part == "ledger" && part.files as usize == part.paths.len()));
    let base = er_core::arch::ArchFacts::parse(DECLARED).unwrap();
    let paths = vec![
        "src/ledger/post.ts".to_string(),
        "docs/notes.md".to_string(),
        "README.md".to_string(),
    ];
    let map = MapAt {
        commit: Some("b".repeat(40)),
        behind: Some(6),
    };

    let found = change::with_change(overlay.clone(), &head, Ok(&base), &at, Some(&paths), map);

    let compare = found.change.as_ref().unwrap();
    assert_eq!(compare.other_ref, MERGE_BASE);
    assert_eq!(compare.other_commit, at.merge_base);
    assert_eq!(compare.commit.as_deref(), Some(at.head.as_str()));
    assert_eq!(compare.error, None);
    assert!(!compare.gone_parts.is_empty());
    assert!(compare.gone_parts.iter().all(|part| !part.layer.is_empty()));
    assert_eq!(found.unowned, ["README.md", "docs/notes.md"]);
    assert_eq!(found.unowned_more, 0);
    assert_eq!(found.touched, ["ledger"]);
    assert_eq!(
        found.changed,
        [wire::ArchChangedPart {
            part: "ledger".into(),
            files: 1,
            paths: vec!["src/ledger/post.ts".into()],
        }]
    );
    assert_eq!(found.map_behind, Some(6));
    assert_eq!(found.map_commit, Some("b".repeat(40)));

    let failed = change::with_change(
        overlay,
        &head,
        Err("The base map was not read".to_string()),
        &at,
        None,
        MapAt::default(),
    );
    let compare = failed.change.unwrap();
    assert_eq!(compare.error.as_deref(), Some("The base map was not read"));
    assert!(compare.new_edges.is_empty() && failed.unowned.is_empty());
}

#[test]
fn a_pr_that_changes_only_files_that_are_not_code_still_changes_the_parts_that_cover_them() {
    let at = OverlayAt {
        head: commit_of(DECLARED),
        merge_base: "a".repeat(40),
        model: EMPTY_MODEL.to_vec(),
    };
    let (head, overlay) = read_overlay(DECLARED, &at).unwrap();
    assert!(overlay.touched.is_empty() && overlay.changed.is_empty());
    let paths = vec![
        "src/ledger/README.md".to_string(),
        "src/ledger/rates.json".to_string(),
        "src/store/schema.json".to_string(),
    ];

    let found = change::with_change(
        overlay,
        &head,
        Ok(&head),
        &at,
        Some(&paths),
        MapAt::default(),
    );

    assert_eq!(found.touched, ["ledger", "store"]);
    let counts: Vec<(&str, u64)> = found
        .changed
        .iter()
        .map(|part| (part.part.as_str(), part.files))
        .collect();
    assert_eq!(counts, [("ledger", 2), ("store", 1)]);
    assert!(found.unowned.is_empty());
}

#[test]
fn the_base_is_the_stored_map_when_the_merge_base_is_its_commit() {
    let world = World::new();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    let commit = commit_of(DECLARED);
    let store_run = |source| {
        let run = er_core::arch_map::ArchRun {
            extractor: ArchRunner::extractor_sha(),
            ..er_core::arch_map::ArchRun::parse(DECLARED, source, "2026-12-25T00:00:00Z".into())
                .unwrap()
        };
        let key = er_store::kinds::arch_map::arch_map_key("northwind", "ledger").unwrap();
        let guard = world
            .store
            .lock_scope(key.scope(), er_store::DEFAULT_LOCK_TIMEOUT)
            .unwrap();
        er_store::kinds::arch_map::store_arch_run_locked(
            &world.store,
            &guard,
            "northwind",
            "ledger",
            run,
        )
        .unwrap();
    };

    store_run(er_core::arch_map::ArchSource::Import);
    let imported = resources
        .base_facts(REMOTE, "/nowhere", &commit)
        .unwrap_err();
    assert_eq!(imported, NO_RUNTIME);

    store_run(er_core::arch_map::ArchSource::Extract);
    let found = resources.base_facts(REMOTE, "/nowhere", &commit).unwrap();
    assert_eq!(found.commit, commit);
    let missed = resources
        .base_facts(REMOTE, "/nowhere", &"d".repeat(40))
        .unwrap_err();
    assert_eq!(missed, NO_RUNTIME);
}

#[test]
fn the_base_map_must_be_of_the_merge_base() {
    let commit = commit_of(DECLARED);
    assert!(change::read_base(DECLARED, &commit).is_ok());
    let error = change::read_base(DECLARED, &"c".repeat(40)).unwrap_err();
    assert!(error.starts_with("The base map is of commit"), "{error}");
    assert!(change::read_base("{}", &commit).is_err());
}

#[cfg(unix)]
#[test]
fn the_map_behind_counts_the_commits_from_the_map_to_the_merge_base() {
    let world = World::new();
    let (root, head) = ledger(&world);
    let main = git(&root, &["rev-parse", "main"]);
    let root = root.to_string_lossy().into_owned();
    assert_eq!(change::map_behind(&CliGit, &root, &main, &main), Some(0));
    assert_eq!(change::map_behind(&CliGit, &root, &main, &head), Some(1));
    assert_eq!(change::map_behind(&CliGit, &root, &head, &main), Some(0));
    let at = OverlayAt {
        head: head.clone(),
        merge_base: main,
        model: EMPTY_MODEL.to_vec(),
    };
    let mut paths = change::changed_paths(&CliGit, &root, &at).unwrap();
    paths.sort();
    assert_eq!(
        paths,
        [
            "architecture.json",
            "src/core/clock.ts",
            "src/ledger/post.ts"
        ]
    );
}

#[cfg(unix)]
#[test]
fn an_overlay_extracts_the_pr_head_against_its_merge_base_with_the_base_model() {
    let world = World::new();
    let (root, head) = ledger(&world);
    let root = root.to_string_lossy().into_owned();
    let target = overlay_target(&CliGit, &root, tip(&head)).unwrap();
    assert_eq!(target.head, head);
    assert_eq!(
        target.merge_base,
        git(Path::new(&root), &["rev-parse", "main"])
    );
    assert!(String::from_utf8_lossy(&target.model).contains("\"ledger\""));

    for (name, bin) in real_runtimes(&world) {
        let resources = Arc::new(ArchResources::in_store(
            world.runner(&bin, TIMEOUT),
            world.store.clone(),
        ));
        let (wake, rx) = waker();
        let (first, started) = resources.overlay(
            Arc::new(CliGit),
            &key(&root, 7),
            Ok(target.clone()),
            wake.clone(),
        );
        assert!(started.available && started.extracting, "{name}");

        rx.recv_timeout(WAIT).unwrap();
        let (version, overlay) =
            resources.overlay(Arc::new(CliGit), &key(&root, 7), Ok(target.clone()), wake);

        assert!(version > first, "{name}");
        assert_eq!(overlay.error, None, "{name}");
        assert!(!overlay.extracting, "{name}");
        assert_eq!(overlay.touched, ["core", "ledger"], "{name}");
        assert_eq!(overlay.importing, ["store", "web"], "{name}");
        assert_eq!(
            ends(&overlay.new_bypasses),
            [("ledger", "x-disk", 1)],
            "{name}"
        );
        assert_eq!(overlay.merge_base, Some(target.merge_base.clone()));
        let change = overlay.change.as_ref().unwrap();
        assert_eq!(change.error, None, "{name}");
        assert_eq!(change.other_commit, target.merge_base, "{name}");
        assert_eq!(
            ends(&change.new_bypasses),
            [("ledger", "x-disk", 1)],
            "{name}"
        );
        assert!(
            change.parts_added.is_empty() && change.parts_removed.is_empty(),
            "{name}"
        );
        assert_eq!(overlay.unowned, ["architecture.json"], "{name}");
        assert_eq!(overlay.map_commit, None, "{name}");
        assert_eq!(
            resources.overlay_versions(),
            [(key(&root, 7), version)],
            "{name}"
        );
    }
}

#[cfg(unix)]
#[test]
fn an_extract_moves_the_map_version_and_stores_the_map() {
    let world = World::new();
    let (root, _) = ledger(&world);
    let root_text = root.to_string_lossy().into_owned();
    let main = git(&root, &["rev-parse", "main"]);
    let mut map: Value = serde_json::from_str(DECLARED).unwrap();
    map["repo"]["commit"] = Value::from(main.clone());
    map["extractor"]["sha"] = Value::from(ArchRunner::extractor_sha());
    let file = world.dir.path().join("main.er-arch.json");
    std::fs::write(&file, map.to_string()).unwrap();
    let bin = world.path("bin");
    fake_node(&bin, &format!("cp '{}' \"$out\"", file.display()));
    let resources = Arc::new(ArchResources::in_store(
        world.runner(&bin, TIMEOUT),
        world.store.clone(),
    ));
    let (wake, rx) = waker();
    let before = resources.map_version(REMOTE);

    assert!(resources.start_extract(
        Arc::new(CliGit),
        world.store.clone(),
        REMOTE,
        &root_text,
        wake.clone()
    ));
    let running = resources.map_held(REMOTE);
    assert!(running.extracting && running.version > before);
    assert!(!resources.start_extract(
        Arc::new(CliGit),
        world.store.clone(),
        REMOTE,
        &root_text,
        wake
    ));
    rx.recv_timeout(WAIT).unwrap();

    let done = resources.map_held(REMOTE);
    assert!(!done.extracting && done.version > running.version);
    assert_eq!(done.error, None);
    assert_eq!(done.runtime, wire::ArchRuntime::Node);
    let cache = load_arch_map("northwind", "ledger", &world.store).unwrap();
    assert_eq!(cache.latest().unwrap().commit, main);
    assert_eq!(
        map_in(&world.store, REMOTE, &root_text, &[]).commit,
        Some(main)
    );
}

#[cfg(unix)]
#[test]
fn an_extract_with_no_runtime_says_what_to_install() {
    let world = World::new();
    let (root, _) = ledger(&world);
    let root_text = root.to_string_lossy().into_owned();
    let resources = Arc::new(ArchResources::in_store(
        no_runtime(&world),
        world.store.clone(),
    ));
    let (wake, rx) = waker();

    resources.start_extract(
        Arc::new(CliGit),
        world.store.clone(),
        REMOTE,
        &root_text,
        wake,
    );
    rx.recv_timeout(WAIT).unwrap();

    let held = resources.map_held(REMOTE);
    assert_eq!(held.error.as_deref(), Some(NO_RUNTIME));
    assert_eq!(held.runtime, wire::ArchRuntime::Missing);
}

#[test]
fn an_import_moves_the_map_version() {
    let world = World::new();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    let before = resources.map_version(REMOTE);
    resources.import(&world.store, REMOTE, DECLARED).unwrap();
    assert!(resources.map_version(REMOTE) > before);
    assert!(resources.import(&world.store, REMOTE, "{}").is_err());
}

#[test]
fn inside_a_part_reads_its_folders_and_the_parts_around_it_from_the_stored_map() {
    let world = World::new();
    let empty = inside_in(&world.store, REMOTE, "/ledger", "web");
    assert!(empty.commit.is_none() && empty.parts.is_empty());
    import_arch(&world.store, REMOTE, DECLARED).unwrap();

    let web = inside_in(&world.store, REMOTE, "/ledger", "web");

    assert_eq!((web.part.as_str(), web.folder.as_str()), ("web", "src/web"));
    assert!(web.error.is_none());
    let routes = web.parts.iter().find(|p| p.id == "web/routes").unwrap();
    assert_eq!(routes.paths, ["src/web/routes/**"]);
    assert_eq!(routes.label, "routes");
    let ledger = web.parts.iter().find(|p| p.id == "ledger").unwrap();
    assert_eq!(ledger.layer, "Calls into");
    assert!(web.doors.contains(&"ledger".to_string()));
    assert!(web.doors.contains(&"x-svc-stripe".to_string()));
    assert!(!web.parts.iter().any(|p| p.id == "x-svc-stripe"));
    assert!(ends(&web.edges).contains(&("web/main.ts", "web/routes", 1)));

    let missing = inside_in(&world.store, REMOTE, "/ledger", "nowhere");
    assert!(missing.error.is_some() && missing.parts.is_empty());
}

#[test]
fn inside_a_part_the_child_that_skips_a_port_is_a_finding_until_it_is_marked_on_purpose() {
    let world = World::new();
    let root = tempfile::tempdir().unwrap();
    let root_text = root.path().to_string_lossy().into_owned();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    import_arch(&world.store, REMOTE, DECLARED).unwrap();
    let skips = |inside: &wire::ArchInside| {
        inside
            .findings
            .iter()
            .flatten()
            .filter(|f| f.kind == wire::ArchFindingKind::PortBypass)
            .filter_map(|f| f.edge.clone().map(|e| (e.from, e.to, f.port.clone())))
            .collect::<Vec<_>>()
    };
    let web = inside_in(&world.store, REMOTE, &root_text, "web");
    let found = skips(&web);
    assert_eq!(found.len(), 1, "{:?}", web.findings);
    let (from, to, port) = found[0].clone();
    assert!(from.starts_with("web/"));
    assert_eq!(
        (to.as_str(), port.as_deref()),
        ("x-svc-stripe", Some("pay"))
    );
    let call = web
        .edges
        .iter()
        .find(|e| e.from == from && e.to == to)
        .unwrap();
    assert!(!call.allowed);

    let marked = resources
        .mark_on_purpose_in(&world.store, REMOTE, &root_text, &from, &to)
        .unwrap();

    assert!(marked.added);
    let text = std::fs::read_to_string(&marked.path).unwrap();
    assert!(text.contains("\"path\": \"src/web/"), "{text}");
    let web = inside_in(&world.store, REMOTE, &root_text, "web");
    assert!(skips(&web).is_empty());
    assert!(
        web.edges
            .iter()
            .find(|e| e.from == from && e.to == to)
            .unwrap()
            .allowed
    );
}

#[test]
fn marking_a_call_on_purpose_writes_the_model_and_moves_the_map() {
    let world = World::new();
    let root = tempfile::tempdir().unwrap();
    let root_text = root.path().to_string_lossy().into_owned();
    let resources = ArchResources::in_store(no_runtime(&world), world.store.clone());
    assert!(matches!(
        resources.mark_on_purpose_in(&world.store, REMOTE, &root_text, "web", "x-svc-stripe"),
        Err(crate::arch::exception::MarkError::NoMap)
    ));
    import_arch(&world.store, REMOTE, DECLARED).unwrap();
    let flagged = |map: &wire::ArchMap| {
        map.findings.iter().any(|f| {
            f.kind == wire::ArchFindingKind::PortBypass
                && f.edge.as_ref().is_some_and(|e| e.from == "web")
        })
    };
    assert!(flagged(&map_in(&world.store, REMOTE, &root_text, &[])));
    let before = resources.map_version(REMOTE);

    let marked = resources
        .mark_on_purpose_in(&world.store, REMOTE, &root_text, "web", "x-svc-stripe")
        .unwrap();

    assert!(marked.added);
    assert!(resources.map_version(REMOTE) > before);
    let map = map_in(&world.store, REMOTE, &root_text, &[]);
    assert!(!flagged(&map));
    let call = map
        .edges
        .iter()
        .find(|e| e.from == "web" && e.to == "x-svc-stripe")
        .unwrap();
    assert!(call.allowed);
}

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

fn link(from: &str, to: &str, references: u64) -> wire::ArchEdge {
    wire::ArchEdge {
        from: from.into(),
        to: to.into(),
        references,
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
    }];

    let map = map_in(&world.store, REMOTE, "/ledger", &docs);

    assert_eq!(map.commit, Some(commit_of(DECLARED)));
    assert_eq!(map.error, None);
    assert_eq!(map.parts.first().map(|p| p.layer.as_str()), Some("Front"));
    assert_eq!(map.parts.last().map(|p| p.layer.as_str()), Some("Core"));
    let ledger = map.parts.iter().find(|p| p.id == "ledger").unwrap();
    assert_eq!(ledger.doc_id.as_deref(), Some("d-1"));
    assert_eq!(ledger.doc_freshness, Some(wire::Freshness::Aging));
    assert!(ledger.files > 0);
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
    let (from, port) = (&bypass.parts[0], &bypass.parts[1]);
    assert!(
        map.edges.iter().any(|e| &e.from == from
            && bypass.summary == format!("Reaches {} without going through {port}", e.to)),
        "desktop-ui archLayout.ts bypassKeys reads this wording: {}",
        bypass.summary
    );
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
    assert_eq!(overlay.new_edges, [link("ledger", "x-disk", 1)]);
    assert_eq!(overlay.new_bypasses, [link("ledger", "x-disk", 1)]);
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
    let resources = Arc::new(ArchResources::new(world.runner(&bin, TIMEOUT)));
    let (wake, _rx) = waker();
    let target = overlay_target(&CliGit, &root, tip(&missing));
    let (version, overlay) = resources.overlay(&key(&root, 7), target.clone(), wake.clone());
    assert!(!overlay.available && !overlay.extracting);
    assert_eq!(overlay.unavailable_reason.as_deref(), Some(FETCH_IT));
    assert_eq!(overlay.error, None);
    let (again, _) = resources.overlay(&key(&root, 7), target.clone(), wake);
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
    let resources = Arc::new(ArchResources::new(no_runtime(&world)));
    let (wake, _rx) = waker();
    let target = overlay_target(&CliGit, &root_text, tip(&fetched));
    assert_eq!(target, Err(FETCH_IT.to_string()));
    assert_eq!(
        resources.heads_here(&CliGit, &root_text, &[&fetched, &head]),
        [false, true]
    );
    let (fetched_version, _) = resources.overlay(&key(&root_text, 7), target, wake);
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
    let resources = ArchResources::new(no_runtime(&world));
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
    let resources = Arc::new(ArchResources::new(world.runner(&bin, TIMEOUT)));
    let (wake, rx) = waker();
    let target = overlay_target(&CliGit, &root, tip(&head));
    resources.overlay(&key(&root, 7), target.clone(), wake.clone());
    rx.recv_timeout(WAIT).unwrap();

    let (failed, overlay) = resources.overlay(&key(&root, 7), target.clone(), wake.clone());
    assert!(overlay.error.is_some() && !overlay.extracting);
    let (still, _) = resources.overlay(&key(&root, 7), target.clone(), wake.clone());
    assert_eq!(still, failed);
    assert!(rx.try_recv().is_err());

    resources.import(&world.store, REMOTE, DECLARED).unwrap();
    let retried = watched_version(&resources, &root, &head);
    assert!(retried > failed);
    let (_, again) = resources.overlay(&key(&root, 7), target, wake);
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
    let resources = Arc::new(ArchResources::new(world.runner(&bin, TIMEOUT)));
    let (wake, rx) = waker();
    let first = overlay_target(&CliGit, &root, tip(&head)).unwrap();
    let moved = OverlayAt {
        head: "b".repeat(40),
        ..first.clone()
    };

    resources.overlay(&key(&root, 7), Ok(first.clone()), wake.clone());
    for _ in 0..3 {
        let (_, waiting) = resources.overlay(&key(&root, 7), Ok(moved.clone()), wake.clone());
        assert!(waiting.extracting);
    }
    rx.recv_timeout(WAIT).unwrap();
    rx.recv_timeout(WAIT).unwrap();

    let (_, overlay) = resources.overlay(&key(&root, 7), Ok(moved.clone()), wake);
    assert!(overlay.error.is_some() && !overlay.extracting);
    assert_eq!(overlay.head, Some(moved.head.clone()));
    let runs = std::fs::read_to_string(&log).unwrap();
    assert_eq!(runs.lines().collect::<Vec<_>>(), [&first.head, &moved.head]);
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
    let resources = Arc::new(ArchResources::new(world.runner(&bin, TIMEOUT)));
    let (wake, rx) = waker();
    let first = overlay_target(&CliGit, &root, tip(&head)).unwrap();
    let moved = OverlayAt {
        head: "b".repeat(40),
        ..first.clone()
    };

    resources.overlay(&key(&root, 7), Ok(first.clone()), wake.clone());
    resources.overlay(&key(&root, 7), Ok(moved), wake.clone());
    let (_, gone) = resources.overlay(&key(&root, 7), Err("no PR head".into()), wake.clone());
    assert_eq!(gone.unavailable_reason.as_deref(), Some("no PR head"));
    rx.recv_timeout(WAIT).unwrap();

    assert!(rx.recv_timeout(Duration::from_secs(2)).is_err());
    let runs = std::fs::read_to_string(&log).unwrap();
    assert_eq!(runs.lines().collect::<Vec<_>>(), [&first.head]);
}

#[test]
fn an_extract_with_no_change_block_is_an_error_not_an_empty_overlay() {
    let at = OverlayAt {
        head: commit_of(DECLARED),
        merge_base: "a".repeat(40),
        model: EMPTY_MODEL.to_vec(),
    };
    let error = overlay_of(DECLARED, &at).unwrap_err();
    assert!(error.starts_with("No change was computed"), "{error}");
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
        let resources = Arc::new(ArchResources::new(world.runner(&bin, TIMEOUT)));
        let (wake, rx) = waker();
        let (first, started) = resources.overlay(&key(&root, 7), Ok(target.clone()), wake.clone());
        assert!(started.available && started.extracting, "{name}");

        rx.recv_timeout(WAIT).unwrap();
        let (version, overlay) = resources.overlay(&key(&root, 7), Ok(target.clone()), wake);

        assert!(version > first, "{name}");
        assert_eq!(overlay.error, None, "{name}");
        assert!(!overlay.extracting, "{name}");
        assert_eq!(overlay.touched, ["core", "ledger"], "{name}");
        assert_eq!(overlay.importing, ["store", "web"], "{name}");
        assert_eq!(
            overlay.new_bypasses,
            [link("ledger", "x-disk", 1)],
            "{name}"
        );
        assert_eq!(overlay.merge_base, Some(target.merge_base.clone()));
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
    let resources = Arc::new(ArchResources::new(world.runner(&bin, TIMEOUT)));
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
    let resources = Arc::new(ArchResources::new(no_runtime(&world)));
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
    let resources = ArchResources::new(no_runtime(&world));
    let before = resources.map_version(REMOTE);
    resources.import(&world.store, REMOTE, DECLARED).unwrap();
    assert!(resources.map_version(REMOTE) > before);
    assert!(resources.import(&world.store, REMOTE, "{}").is_err());
}

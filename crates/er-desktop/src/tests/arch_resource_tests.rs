use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Arc;
use std::time::{Duration, Instant};

use er_protocol::{ArchMap, ArchOverlay, Command, ErErrorKind, Resource, ResourceKey};
use er_service::app_records::sidebar::PrInfo;
use er_service::arch::resource::{ArchResources, FETCH_IT, MAX_HELD_PARTS};
use er_service::arch::ArchRunner;
use er_service::test_support::{er_git, er_github, er_store};

use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::resources;
use crate::state::DesktopState;

const REMOTE: &str = "northwind/ledger";
const DECLARED: &str = include_str!("../../../er-core/src/arch/fixtures/declared.er-arch.json");

#[cfg(test)]
fn git(root: &Path, args: &[&str]) -> String {
    let out = Process::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "Ledger Dev")
        .env("GIT_AUTHOR_EMAIL", "dev@northwind.test")
        .env("GIT_COMMITTER_NAME", "Ledger Dev")
        .env("GIT_COMMITTER_EMAIL", "dev@northwind.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Ledger {
    dir: ReviewFlowTestDir,
    root: String,
    main: String,
    pr_head: String,
}

fn ledger() -> Ledger {
    let dir = ReviewFlowTestDir::new();
    let root = dir.path().join("ledger");
    std::fs::create_dir_all(root.join("src")).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("src/post.ts"), "export const post = 1;\n").unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "ledger"]);
    let main = git(&root, &["rev-parse", "HEAD"]);
    git(&root, &["checkout", "-q", "-b", "pr"]);
    std::fs::write(root.join("src/post.ts"), "export const post = 2;\n").unwrap();
    git(&root, &["commit", "-q", "-am", "post two"]);
    let pr_head = git(&root, &["rev-parse", "HEAD"]);
    git(&root, &["checkout", "-q", "main"]);
    Ledger {
        root: root.to_string_lossy().into_owned(),
        dir,
        main,
        pr_head,
    }
}

#[cfg(unix)]
fn fake_node(dir: &Path, map: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v20.0.0; exit 0; fi\nout=\"\"; prev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"-o\" ] && out=\"$a\"; prev=\"$a\"; done\ncp '{}' \"$out\"\n",
        map.display()
    );
    let node = bin.join("node");
    std::fs::write(&node, script).unwrap();
    std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn map_at(ledger: &Ledger, commit: &str) -> PathBuf {
    let mut map: serde_json::Value = serde_json::from_str(DECLARED).unwrap();
    map["repo"]["commit"] = commit.into();
    map["extractor"]["sha"] = ArchRunner::extractor_sha().into();
    let path = ledger.dir.path().join(format!("{commit}.er-arch.json"));
    std::fs::write(&path, map.to_string()).unwrap();
    path
}

fn in_storage(ledger: &Ledger, test: impl FnOnce(&mut DesktopState)) {
    let storage = ledger.dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || {
        let mut state = review_flow_test_state(&ledger.dir);
        state.ports = er_github::Ports::with_git(Arc::new(er_git::CliGit));
        test(&mut state);
    });
}

#[cfg(unix)]
fn with_fake_node(state: &mut DesktopState, ledger: &Ledger) {
    let bin = fake_node(ledger.dir.path(), &map_at(ledger, &ledger.main));
    let path = std::env::join_paths([bin, PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    let runner = ArchRunner::on_path(ledger.dir.path().join("tools"), path.unwrap());
    state.arch = Arc::new(ArchResources::new(runner));
}

fn map_key(root: &str) -> ResourceKey {
    ResourceKey::ArchMap {
        remote: REMOTE.into(),
        root: root.into(),
    }
}

fn fetch_map(state: &DesktopState, root: &str) -> (u64, ArchMap) {
    let fetched = resources::fetch(state, map_key(root)).unwrap();
    let Resource::ArchMap(map) = fetched.value else {
        panic!("not a map: {:?}", fetched.value);
    };
    (fetched.version.0, *map)
}

fn fetch_overlay(state: &DesktopState, root: &str, pr: u64) -> (u64, ArchOverlay) {
    let key = ResourceKey::ArchOverlay {
        remote: REMOTE.into(),
        root: root.into(),
        pr,
    };
    let fetched = resources::fetch(state, key).unwrap();
    let Resource::ArchOverlay(overlay) = fetched.value else {
        panic!("not an overlay: {:?}", fetched.value);
    };
    (fetched.version.0, *overlay)
}

fn pr(number: u64, head_oid: &str) -> PrInfo {
    serde_json::from_value(serde_json::json!({
        "number": number,
        "title": format!("Post entry {number}"),
        "head_ref": format!("post-{number}"),
        "head_oid": head_oid,
        "base_ref": "main",
        "state": "OPEN",
        "is_draft": false,
        "author": "ledger-dev",
    }))
    .unwrap()
}

#[cfg(unix)]
#[test]
fn an_extract_moves_the_map_version_and_shows_the_map_of_the_default_branch() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        with_fake_node(state, &ledger);
        let (before, empty) = fetch_map(state, &ledger.root);
        assert_eq!(empty.commit, None);
        assert_eq!(empty.runtime, er_protocol::ArchRuntime::Node);

        resources::send(
            state,
            Command::ExtractArch {
                root: ledger.root.clone(),
            },
        )
        .unwrap();

        let deadline = Instant::now() + Duration::from_secs(30);
        let (after, map) = loop {
            let (version, map) = fetch_map(state, &ledger.root);
            if !map.extracting {
                break (version, map);
            }
            assert!(Instant::now() < deadline, "the extract did not finish");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(after > before);
        assert_eq!(map.error, None);
        assert_eq!(map.commit.as_deref(), Some(ledger.main.as_str()));
        assert!(map.parts.iter().any(|part| part.id == "ledger"));
        assert!(!map.findings.is_empty());
        assert_eq!(
            resources::version(state, map_key(&ledger.root)).unwrap().0,
            after
        );
    });
}

#[test]
fn an_import_moves_the_version_and_a_bad_file_is_invalid() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let (before, _) = fetch_map(state, &ledger.root);
        let import = |json: &str| {
            resources::send(
                state,
                Command::ImportArch {
                    root: ledger.root.clone(),
                    json: json.into(),
                },
            )
        };

        let ack = import(DECLARED).unwrap();

        let (after, map) = fetch_map(state, &ledger.root);
        assert!(after > before);
        assert!(map.commit.is_some());
        let changed = ack
            .changed
            .iter()
            .find(|change| change.key == map_key(&ledger.root))
            .expect("the ack names the map key");
        assert_eq!(changed.version.0, after);
        assert_eq!(import("{}").unwrap_err().kind, ErErrorKind::Invalid);
    });
}

#[test]
fn a_file_search_reads_the_stored_map_and_moves_with_it() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let key = ResourceKey::ArchFiles {
            remote: REMOTE.into(),
            root: ledger.root.clone(),
            query: "clock".into(),
        };
        let search = |state: &DesktopState| {
            let fetched = resources::fetch(state, key.clone()).unwrap();
            let Resource::ArchFiles(found) = fetched.value else {
                panic!("not a file search: {:?}", fetched.value);
            };
            (fetched.version.0, found)
        };
        let (before, empty) = search(state);
        assert!(empty.files.is_empty());

        fetch_map(state, &ledger.root);
        resources::send(
            state,
            Command::ImportArch {
                root: ledger.root.clone(),
                json: DECLARED.into(),
            },
        )
        .unwrap();

        let (after, found) = search(state);
        assert!(after > before);
        assert_eq!(resources::version(state, key.clone()).unwrap().0, after);
        let hits: Vec<(&str, &str)> = found
            .files
            .iter()
            .map(|hit| (hit.path.as_str(), hit.part.as_str()))
            .collect();
        assert_eq!(hits, [("src/core/clock.ts", "core")]);
    });
}

#[test]
fn inside_a_part_reads_the_stored_map_and_moves_with_it() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let key = ResourceKey::ArchPart {
            remote: REMOTE.into(),
            root: ledger.root.clone(),
            part: "web".into(),
        };
        let inside = |state: &DesktopState| {
            let fetched = resources::fetch(state, key.clone()).unwrap();
            let Resource::ArchPart(found) = fetched.value else {
                panic!("not a part's inside: {:?}", fetched.value);
            };
            (fetched.version.0, found)
        };
        let (before, empty) = inside(state);
        assert!(empty.parts.is_empty());

        fetch_map(state, &ledger.root);
        resources::send(
            state,
            Command::ImportArch {
                root: ledger.root.clone(),
                json: DECLARED.into(),
            },
        )
        .unwrap();

        let (after, found) = inside(state);
        assert!(after > before);
        assert_eq!(resources::version(state, key.clone()).unwrap().0, after);
        assert_eq!(found.folder, "src/web");
        assert!(found.parts.iter().any(|part| part.id == "web/routes"));
    });
}

#[test]
fn an_opened_part_is_pushed_when_the_stored_map_moves_or_a_call_is_marked() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let key = ResourceKey::ArchPart {
            remote: REMOTE.into(),
            root: ledger.root.clone(),
            part: "web".into(),
        };
        assert_eq!(watched_at(state, &key), None);
        fetch_map(state, &ledger.root);
        let opened = resources::fetch(state, key.clone()).unwrap().version.0;
        assert_eq!(watched_at(state, &key), Some(opened));

        resources::send(
            state,
            Command::ImportArch {
                root: ledger.root.clone(),
                json: DECLARED.into(),
            },
        )
        .unwrap();
        let imported = watched_at(state, &key).unwrap();
        assert!(imported > opened);
        assert_eq!(resources::version(state, key.clone()).unwrap().0, imported);

        resources::send(
            state,
            Command::MarkArchException {
                root: ledger.root.clone(),
                from: "web".into(),
                to: "x-svc-stripe".into(),
            },
        )
        .unwrap();
        let marked = watched_at(state, &key).unwrap();
        assert!(marked > imported);
        assert_eq!(
            resources::fetch(state, key.clone()).unwrap().version.0,
            marked
        );
    });
}

#[test]
fn a_version_check_on_an_evicted_part_holds_it_again() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let key = ResourceKey::ArchPart {
            remote: REMOTE.into(),
            root: ledger.root.clone(),
            part: "web".into(),
        };
        fetch_map(state, &ledger.root);
        let opened = resources::fetch(state, key.clone()).unwrap().version.0;
        for n in 0..MAX_HELD_PARTS {
            state
                .arch
                .hold_part(REMOTE, &ledger.root, &format!("part-{n}"));
        }
        assert_eq!(watched_at(state, &key), None);

        let checked = resources::version(state, key.clone()).unwrap().0;
        assert_eq!(checked, opened);
        assert_eq!(watched_at(state, &key), Some(opened));
        assert!(state.arch.held_parts().contains(&(
            REMOTE.into(),
            ledger.root.clone(),
            "web".into()
        )));
    });
}

#[test]
fn marking_a_call_on_purpose_writes_architecture_json_and_moves_the_map() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        fetch_map(state, &ledger.root);
        let mark = |from: &str| {
            resources::send(
                state,
                Command::MarkArchException {
                    root: ledger.root.clone(),
                    from: from.into(),
                    to: "x-svc-stripe".into(),
                },
            )
        };
        assert_eq!(mark("web").unwrap_err().kind, ErErrorKind::NotFound);
        resources::send(
            state,
            Command::ImportArch {
                root: ledger.root.clone(),
                json: DECLARED.into(),
            },
        )
        .unwrap();
        let (before, _) = fetch_map(state, &ledger.root);

        mark("web").unwrap();

        let (after, map) = fetch_map(state, &ledger.root);
        assert!(after > before);
        let model =
            std::fs::read_to_string(Path::new(&ledger.root).join("architecture.json")).unwrap();
        assert!(model.contains("\"service:stripe\""));
        assert!(map
            .edges
            .iter()
            .any(|edge| edge.from == "web" && edge.to == "x-svc-stripe" && edge.allowed));
        assert_eq!(mark("nowhere").unwrap_err().kind, ErErrorKind::NotFound);
    });
}

#[test]
fn an_extract_for_a_folder_with_no_repository_is_not_found() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let error = resources::send(
            state,
            Command::ExtractArch {
                root: "/nowhere/ledger".into(),
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErErrorKind::NotFound);
    });
}

#[test]
fn a_pr_whose_head_is_not_here_is_unavailable_and_not_an_error() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let missing = "f".repeat(40);
        state
            .app_owner
            .pr_cache()
            .lock()
            .unwrap()
            .insert(REMOTE.into(), vec![pr(7, &missing), pr(8, &ledger.pr_head)]);

        let (_, map) = fetch_map(state, &ledger.root);
        let choices: Vec<(u64, bool)> =
            map.prs.iter().map(|pr| (pr.number, pr.available)).collect();
        assert_eq!(choices, [(7, false), (8, true)]);

        let (version, overlay) = fetch_overlay(state, &ledger.root, 7);
        assert!(!overlay.available && !overlay.extracting);
        assert_eq!(overlay.unavailable_reason.as_deref(), Some(FETCH_IT));
        assert_eq!(overlay.error, None);
        let key = ResourceKey::ArchOverlay {
            remote: REMOTE.into(),
            root: ledger.root.clone(),
            pr: 7,
        };
        assert_eq!(resources::version(state, key).unwrap().0, version);

        let (_, unlisted) = fetch_overlay(state, &ledger.root, 9);
        assert!(!unlisted.available);
        assert!(unlisted.unavailable_reason.is_some());
    });
}

fn watched_at(state: &DesktopState, key: &ResourceKey) -> Option<u64> {
    resources::watched(state)
        .get(&resources::Watched::Sidebar(key.clone()))
        .copied()
}

#[test]
fn a_head_fetched_or_moved_moves_the_watched_overlay_and_map_with_no_fetch() {
    let ledger = ledger();
    let root = Path::new(&ledger.root);
    let fork = ledger.dir.path().join("fork");
    git(
        ledger.dir.path(),
        &["clone", "-q", &ledger.root, &fork.to_string_lossy()],
    );
    git(&fork, &["checkout", "-q", "pr"]);
    std::fs::write(fork.join("src/post.ts"), "export const post = 3;\n").unwrap();
    git(&fork, &["commit", "-q", "-am", "post three"]);
    let pushed = git(&fork, &["rev-parse", "HEAD"]);
    in_storage(&ledger, |state| {
        let set_head = |head: &str| {
            state
                .app_owner
                .pr_cache()
                .lock()
                .unwrap()
                .insert(REMOTE.into(), vec![pr(7, head)]);
        };
        set_head(&pushed);
        let overlay_key = ResourceKey::ArchOverlay {
            remote: REMOTE.into(),
            root: ledger.root.clone(),
            pr: 7,
        };
        let (_, map) = fetch_map(state, &ledger.root);
        assert!(!map.prs[0].available);
        let (_, overlay) = fetch_overlay(state, &ledger.root, 7);
        assert_eq!(overlay.unavailable_reason.as_deref(), Some(FETCH_IT));
        let overlay_before = watched_at(state, &overlay_key).unwrap();
        let map_before = resources::arch::map_version(state, REMOTE, &ledger.root);

        git(
            root,
            &[
                "fetch",
                "-q",
                &fork.to_string_lossy(),
                "pr:refs/er/pr/7/head",
            ],
        );

        let overlay_local = watched_at(state, &overlay_key).unwrap();
        assert!(overlay_local > overlay_before);
        let map_local = resources::arch::map_version(state, REMOTE, &ledger.root);
        assert!(map_local > map_before);
        let (_, map) = fetch_map(state, &ledger.root);
        assert!(map.prs[0].available);

        set_head(&ledger.pr_head);
        assert!(watched_at(state, &overlay_key).unwrap() > overlay_local);
    });
}

#[cfg(unix)]
fn node_by_rev(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("rev-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v20.0.0; exit 0; fi\nout=\"\"; rev=\"\"; prev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"-o\" ] && out=\"$a\"; [ \"$prev\" = \"--rev\" ] && rev=\"$a\"; prev=\"$a\"; done\ncp '{}'/\"$rev\".er-arch.json \"$out\"\n",
        dir.display()
    );
    let node = bin.join("node");
    std::fs::write(&node, script).unwrap();
    std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn fixture_at(ledger: &Ledger, json: &str, commit: &str) -> String {
    let mut map: serde_json::Value = serde_json::from_str(json).unwrap();
    map["repo"]["commit"] = commit.into();
    map["extractor"]["sha"] = ArchRunner::extractor_sha().into();
    let text = map.to_string();
    std::fs::write(
        ledger.dir.path().join(format!("{commit}.er-arch.json")),
        &text,
    )
    .unwrap();
    text
}

fn compare(state: &DesktopState, root: &str, other_ref: &str) -> Result<(), er_protocol::ErError> {
    resources::send(
        state,
        Command::CompareArch {
            root: root.into(),
            other_ref: other_ref.into(),
        },
    )
    .map(|_| ())
}

#[cfg(unix)]
#[test]
fn main_compares_with_the_newest_release_and_no_release_hides_the_toggle() {
    const RELEASE: &str = include_str!("../../../er-core/src/arch/fixtures/release.er-arch.json");
    const MAIN: &str = include_str!("../../../er-core/src/arch/fixtures/main.er-arch.json");
    let ledger = ledger();
    let root = Path::new(&ledger.root);
    let main_map = fixture_at(&ledger, MAIN, &ledger.main);
    fixture_at(&ledger, RELEASE, &ledger.pr_head);
    in_storage(&ledger, |state| {
        let bin = node_by_rev(ledger.dir.path());
        let path = std::env::join_paths([bin, PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        let runner = ArchRunner::on_path(ledger.dir.path().join("tools"), path.unwrap());
        state.arch = Arc::new(ArchResources::new(runner));

        let (before, map) = fetch_map(state, &ledger.root);
        assert_eq!(map.release, None);
        assert_eq!(map.compare, None);
        let none = compare(state, &ledger.root, "origin/release/v1.0.0").unwrap_err();
        assert_eq!(none.kind, ErErrorKind::NotFound);

        git(
            root,
            &[
                "update-ref",
                "refs/remotes/origin/release/v0.9.0",
                &ledger.main,
            ],
        );
        git(
            root,
            &[
                "update-ref",
                "refs/remotes/origin/release/v0.10.0",
                &ledger.pr_head,
            ],
        );
        let (shown, map) = fetch_map(state, &ledger.root);
        assert!(shown > before);
        assert_eq!(map.release.as_deref(), Some("origin/release/v0.10.0"));

        let older = compare(state, &ledger.root, "origin/release/v0.9.0").unwrap_err();
        assert_eq!(older.kind, ErErrorKind::Invalid);

        compare(state, &ledger.root, "origin/release/v0.10.0").unwrap();
        let (_, map) = fetch_map(state, &ledger.root);
        let unmapped = map.compare.expect("a compare with no main map says why");
        assert_eq!(
            unmapped.error.as_deref(),
            Some(er_service::arch::resource::NO_MAIN_MAP)
        );

        resources::send(
            state,
            Command::ImportArch {
                root: ledger.root.clone(),
                json: main_map.clone(),
            },
        )
        .unwrap();
        compare(state, &ledger.root, "origin/release/v0.10.0").unwrap();

        let deadline = Instant::now() + Duration::from_secs(30);
        let (after, done) = loop {
            let (version, map) = fetch_map(state, &ledger.root);
            let compare = map.compare.expect("the compare is held");
            if !compare.extracting {
                break (version, compare);
            }
            assert!(Instant::now() < deadline, "the compare did not finish");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(after > shown);
        assert_eq!(done.error, None);
        assert_eq!(done.other_ref, "origin/release/v0.10.0");
        assert_eq!(done.other_commit, ledger.pr_head);
        assert_eq!(done.commit.as_deref(), Some(ledger.main.as_str()));
        assert_eq!(done.parts_added, ["audit"]);
        assert_eq!(done.parts_removed, ["reports"]);
        assert_eq!(done.layer_moves.len(), 1);
        assert!(!done.new_edges.is_empty() && !done.gone_edges.is_empty());
        assert_eq!(done.new_bypasses.len(), 1);
        assert_eq!(done.gone_bypasses.len(), 1);

        git(
            root,
            &["update-ref", "-d", "refs/remotes/origin/release/v0.9.0"],
        );
        git(
            root,
            &["update-ref", "-d", "refs/remotes/origin/release/v0.10.0"],
        );
        let (hidden, map) = fetch_map(state, &ledger.root);
        assert!(hidden > after);
        assert_eq!(map.release, None);
        assert_eq!(map.compare, None);
    });
}

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use er_core::activity::{ActivityEntry, ActivityResult};
use er_git::CliGit;
use er_store::kinds::activity::load_journal;
use er_store::kinds::arch_map::load_arch_map;
use serde_json::Value;

use super::*;

const REMOTE: &str = "northwind/ledger";
const FIXTURE: &str = include_str!("../../../er-core/src/arch/fixtures/declared.er-arch.json");
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

pub(super) struct World {
    pub(super) dir: tempfile::TempDir,
    pub(super) store: ArtifactStore,
}

impl World {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path().join("storage"));
        Self { dir, store }
    }

    pub(super) fn path(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    pub(super) fn runner(&self, bin: &Path, timeout: Duration) -> ArchRunner {
        ArchRunner::with(
            self.path("tools"),
            std::env::join_paths([
                bin.to_path_buf(),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
            ])
            .unwrap(),
            ScriptLimits {
                timeout,
                max_output: MAX_LOG_BYTES,
            },
        )
    }

    fn entries(&self) -> Vec<ActivityEntry> {
        load_journal("northwind", "ledger", &self.store)
            .map(|journal| journal.entries)
            .unwrap_or_default()
    }

    fn map_of(&self, commit: &str) -> PathBuf {
        self.map_with(commit, |_| {})
    }

    fn map_with(&self, commit: &str, change: impl FnOnce(&mut Value)) -> PathBuf {
        let mut map: Value = serde_json::from_str(FIXTURE).unwrap();
        change(&mut map);
        map["repo"]["commit"] = Value::from(commit);
        map["extractor"]["sha"] = Value::from(ArchRunner::extractor_sha());
        map["warnings"] = serde_json::json!(["one"]);
        let path = self.dir.path().join(format!("{commit}.er-arch.json"));
        std::fs::write(&path, map.to_string()).unwrap();
        path
    }
}

#[cfg(unix)]
pub(super) fn fake_node(dir: &Path, mode: &str) {
    use std::os::unix::fs::PermissionsExt;
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v20.0.0; exit 0; fi\nout=\"\"; prev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"-o\" ] && out=\"$a\"; prev=\"$a\"; done\n{mode}\n"
    );
    let path = dir.join("node");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn map_entries(world: &World) -> Vec<ActivityEntry> {
    world
        .entries()
        .into_iter()
        .filter(|entry| entry.area == ActivityArea::Map)
        .collect()
}

#[cfg(unix)]
#[test]
fn a_run_is_stored_and_journaled_once_and_a_second_ask_is_cached() {
    let world = World::new();
    let bin = world.path("bin");
    let map = world.map_of(COMMIT);
    fake_node(&bin, &format!("cp '{}' \"$out\"", map.display()));
    let runner = world.runner(&bin, TIMEOUT);

    let first = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", COMMIT)
        .unwrap();
    let Extracted::Stored(stored) = first else {
        panic!("{first:?}");
    };
    assert_eq!(stored.commit, COMMIT);
    assert_eq!(stored.extractor, ArchRunner::extractor_sha());
    assert_eq!(stored.warnings, 1);
    assert_eq!(stored.missed, None);
    let cache = load_arch_map("northwind", "ledger", &world.store).unwrap();
    assert_eq!(cache.runs.len(), 1);
    assert_eq!(cache.runs[0].source, ArchSource::Extract);

    let entries = map_entries(&world);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].change.kind, "map_extracted");
    assert_eq!(entries[0].change.subjects, ["warnings:1"]);
    assert_eq!(
        entries[0].trigger,
        ActivityTrigger::MapExtract {
            commit: COMMIT.to_string()
        }
    );
    assert_eq!(entries[0].result, ActivityResult::Applied);

    let again = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", COMMIT)
        .unwrap();
    assert!(matches!(again, Extracted::Cached { .. }), "{again:?}");
    assert_eq!(map_entries(&world).len(), 1);
}

#[cfg(unix)]
#[test]
fn a_run_past_its_timeout_fails_and_is_journaled() {
    let world = World::new();
    let bin = world.path("bin");
    fake_node(&bin, "sleep 30");
    let runner = world.runner(&bin, Duration::from_millis(400));
    let started = Instant::now();
    let error = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", COMMIT)
        .unwrap_err();
    assert!(
        matches!(error, ArchError::Script(ScriptError::TimedOut(_))),
        "{error}"
    );
    assert!(started.elapsed() < Duration::from_secs(15));
    assert!(load_arch_map("northwind", "ledger", &world.store).is_none());
    let entries = map_entries(&world);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].change.kind, "map_extract_failed");
    assert_eq!(entries[0].result, ActivityResult::Invalid);
}

#[cfg(unix)]
#[test]
fn an_oversized_map_is_dropped() {
    let world = World::new();
    let bin = world.path("bin");
    fake_node(
        &bin,
        &format!("head -c {} /dev/zero > \"$out\"", MAX_MAP_BYTES + 1),
    );
    let runner = world.runner(&bin, TIMEOUT);
    let error = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", COMMIT)
        .unwrap_err();
    assert!(
        matches!(error, ArchError::Script(ScriptError::OutputTooLarge { .. })),
        "{error}"
    );
    assert!(load_arch_map("northwind", "ledger", &world.store).is_none());
    assert_eq!(map_entries(&world).len(), 1);
}

#[cfg(unix)]
#[test]
fn a_map_of_the_wrong_format_or_commit_is_refused() {
    let world = World::new();
    let bin = world.path("bin");
    fake_node(&bin, "echo '{\"format\":\"er-arch/9\"}' > \"$out\"");
    let runner = world.runner(&bin, TIMEOUT);
    let error = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", COMMIT)
        .unwrap_err();
    assert!(
        matches!(error, ArchError::Invalid(ArchMapError::Format)),
        "{error}"
    );

    let other = world.map_of(&"f".repeat(40));
    fake_node(&bin, &format!("cp '{}' \"$out\"", other.display()));
    let error = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", COMMIT)
        .unwrap_err();
    assert!(
        matches!(error, ArchError::Invalid(ArchMapError::WrongCommit { .. })),
        "{error}"
    );
    assert!(load_arch_map("northwind", "ledger", &world.store).is_none());
    assert_eq!(map_entries(&world).len(), 2);
}

#[test]
fn no_runtime_is_runtime_missing_and_not_an_error() {
    let world = World::new();
    let bin = world.path("empty-bin");
    let runner = ArchRunner::with(
        world.path("tools"),
        std::env::join_paths([bin]).unwrap(),
        ScriptLimits {
            timeout: TIMEOUT,
            max_output: MAX_LOG_BYTES,
        },
    );
    let got = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", COMMIT)
        .unwrap();
    assert_eq!(got, Extracted::RuntimeMissing);
    assert!(world.entries().is_empty());
}

#[test]
fn an_import_is_validated_stored_and_journaled() {
    let world = World::new();
    let text = std::fs::read_to_string(world.map_of(COMMIT)).unwrap();
    let stored = import_arch(&world.store, REMOTE, &text).unwrap();
    assert_eq!(stored.commit, COMMIT);
    let cache = load_arch_map("northwind", "ledger", &world.store).unwrap();
    assert_eq!(cache.runs[0].source, ArchSource::Import);
    let entries = map_entries(&world);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].change.kind, "map_imported");
    assert_eq!(entries[0].trigger, crate::activity::user(IMPORT_ACTION));

    let refused = import_arch(&world.store, REMOTE, "{\"format\":\"er-arch/9\"}").unwrap_err();
    assert!(matches!(refused, ArchError::Invalid(ArchMapError::Format)));
    assert!(matches!(
        import_arch(&world.store, "not a remote", &text),
        Err(ArchError::NotGithub(_))
    ));
    assert_eq!(map_entries(&world).len(), 1);
}

const LATER: &str = "89abcdef0123456789abcdef0123456789abcdef";

fn invoices_doc(repo: &crate::knowledge::KnowledgeRepo<'_>, title: &str) -> String {
    let new = crate::knowledge::NewDoc {
        title: title.to_string(),
        body: "Invoices post to the ledger once a day.".to_string(),
        routes: vec!["src/invoices/**".to_string()],
        part: Some("billing/invoices".to_string()),
        follows_part: true,
        source: er_core::knowledge::KnowledgeSource::Map,
        commit: None,
    };
    repo.create_doc(crate::activity::user("knowledge_test"), new)
        .unwrap()
        .value
}

fn rename_invoices(map: &mut Value) {
    for part in map["parts"].as_array_mut().unwrap() {
        if part["id"] == "invoices" {
            part["paths"] = serde_json::json!(["src/billing/invoices/**"]);
        }
    }
}

fn knowledge_entries(world: &World, kind: &str) -> Vec<ActivityEntry> {
    world
        .entries()
        .into_iter()
        .filter(|entry| entry.area == ActivityArea::Knowledge && entry.change.kind == kind)
        .collect()
}

#[cfg(unix)]
#[test]
fn a_renamed_part_path_moves_a_following_doc_and_leaves_an_edited_one_until_followed_again() {
    use crate::knowledge::parts::{PART_FOLLOWED, ROUTES_FOLLOWED};
    use crate::knowledge::{DocEdit, KnowledgeEditError, KnowledgeRepo};

    let world = World::new();
    let repo = KnowledgeRepo::new(&world.store, "northwind", "ledger");
    let follower = invoices_doc(&repo, "Invoices");
    let edited = invoices_doc(&repo, "Invoices by hand");
    let refused = repo.follow_part(crate::activity::user("knowledge_test"), &edited);
    assert!(matches!(refused, Err(KnowledgeEditError::Refused(_))));
    repo.edit_doc(
        crate::activity::user("knowledge_test"),
        &edited,
        DocEdit {
            title: "Invoices by hand".to_string(),
            body: "Invoices post to the ledger at noon.".to_string(),
            routes: vec!["src/invoices/**".to_string()],
        },
    )
    .unwrap();

    let bin = world.path("bin");
    let map = world.map_with(LATER, rename_invoices);
    fake_node(&bin, &format!("cp '{}' \"$out\"", map.display()));
    let runner = world.runner(&bin, TIMEOUT);
    let stored = runner
        .extract_arch_at(&world.store, REMOTE, "/ledger", LATER)
        .unwrap();
    assert!(matches!(stored, Extracted::Stored(_)), "{stored:?}");

    let held = repo.read().unwrap();
    let routes = |id: &str| held.doc(id).unwrap().routes.clone();
    assert_eq!(routes(&follower), ["src/billing/invoices/**"]);
    assert_eq!(routes(&edited), ["src/invoices/**"]);
    assert!(held.doc(&edited).unwrap().edited);
    let followed = knowledge_entries(&world, ROUTES_FOLLOWED);
    assert_eq!(followed.len(), 1);
    assert_eq!(followed[0].change.subjects, [follower.as_str()]);
    assert_eq!(
        followed[0].trigger,
        ActivityTrigger::MapExtract {
            commit: LATER.to_string()
        }
    );
    assert_eq!(followed[0].result, ActivityResult::Applied);

    let again = repo
        .follow_part(crate::activity::user("follow_knowledge_part"), &edited)
        .unwrap();
    assert!(again.value);
    let held = repo.read().unwrap();
    let doc = held.doc(&edited).unwrap();
    assert_eq!(doc.routes, ["src/billing/invoices/**"]);
    assert!(doc.follows_part && !doc.edited);
    let kept = knowledge_entries(&world, PART_FOLLOWED);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].change.subjects, [edited.as_str()]);
    assert_eq!(kept[0].result, ActivityResult::Applied);
    let twice = repo
        .follow_part(crate::activity::user("follow_knowledge_part"), &edited)
        .unwrap();
    assert!(!twice.value);
    assert_eq!(knowledge_entries(&world, PART_FOLLOWED).len(), 1);
}

#[test]
fn an_unchanged_map_journals_no_route_change_and_a_doc_with_no_part_cannot_follow_one() {
    use crate::knowledge::parts::ROUTES_FOLLOWED;
    use crate::knowledge::{KnowledgeEditError, KnowledgeRepo, NewDoc};

    let world = World::new();
    let repo = KnowledgeRepo::new(&world.store, "northwind", "ledger");
    invoices_doc(&repo, "Invoices");
    let plain = repo
        .create_doc(
            crate::activity::user("knowledge_test"),
            NewDoc {
                title: "Tax rules".to_string(),
                body: "Rates come from the tax table.".to_string(),
                routes: vec!["src/tax/**".to_string()],
                part: None,
                follows_part: false,
                source: er_core::knowledge::KnowledgeSource::User,
                commit: None,
            },
        )
        .unwrap()
        .value;
    let text = std::fs::read_to_string(world.map_of(COMMIT)).unwrap();
    import_arch(&world.store, REMOTE, &text).unwrap();

    assert!(knowledge_entries(&world, ROUTES_FOLLOWED).is_empty());
    let refused = repo.follow_part(crate::activity::user("knowledge_test"), &plain);
    assert!(matches!(refused, Err(KnowledgeEditError::Refused(_))));
    let missing = repo.follow_part(crate::activity::user("knowledge_test"), "doc-none");
    assert!(matches!(missing, Err(KnowledgeEditError::NoDoc(_))));
}

#[cfg(unix)]
#[test]
fn the_queue_re_extracts_only_a_mapped_repo_at_the_moved_head() {
    let world = World::new();
    let bin = world.path("bin");
    let next = "a".repeat(40);
    let map = world.map_of(&next);
    fake_node(&bin, &format!("cp '{}' \"$out\"", map.display()));
    let queue = ArchQueue::new(world.runner(&bin, TIMEOUT), world.store.clone());
    let moved = HeadMovedFixture::to(&next);
    assert!(!queue.queue(&moved), "an unmapped repo was queued");

    let text = std::fs::read_to_string(world.map_of(COMMIT)).unwrap();
    import_arch(&world.store, REMOTE, &text).unwrap();
    assert!(queue.queue(&moved));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !queue.is_idle() {
        assert!(Instant::now() < deadline, "the re-extract never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
    let cache = load_arch_map("northwind", "ledger", &world.store).unwrap();
    assert_eq!(cache.latest().unwrap().commit, next);
    assert_eq!(cache.runs.len(), 2);
}

#[test]
fn the_queue_notices_a_map_that_is_removed_after_it_was_read() {
    let world = World::new();
    let queue = ArchQueue::new(
        world.runner(&world.path("bin"), TIMEOUT),
        world.store.clone(),
    );
    let text = std::fs::read_to_string(world.map_of(COMMIT)).unwrap();
    import_arch(&world.store, REMOTE, &text).unwrap();
    assert!(queue.has_runs("northwind", "ledger"));

    let key = er_store::kinds::arch_map::arch_map_key("northwind", "ledger").unwrap();
    world.store.delete(&key).unwrap();
    assert!(!queue.has_runs("northwind", "ledger"));
    assert!(!queue.queue(&HeadMovedFixture::to(&"b".repeat(40))));
}

struct HeadMovedFixture;

impl HeadMovedFixture {
    fn to(commit: &str) -> crate::repo_marks::HeadMoved {
        crate::repo_marks::HeadMoved {
            remote: REMOTE.to_string(),
            root: "/ledger".to_string(),
            branch: "main".to_string(),
            from: COMMIT.to_string(),
            to: commit.to_string(),
        }
    }
}

#[cfg(test)]
pub(super) fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@ledger.test")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@ledger.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub(super) fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn ledger_repo(world: &World) -> PathBuf {
    let root = world.path("ledger");
    git(&root, &["init", "-q", "-b", "main"]);
    write(
        &root,
        "src/posting.ts",
        "import { total } from './total';\nexport const post = () => total();\n",
    );
    write(&root, "src/total.ts", "export const total = () => 0;\n");
    write(
        &root,
        "architecture.json",
        r#"{"layers":["app"],"parts":[{"id":"ledger","name":"Ledger","layer":"app","paths":["src/**"]}]}"#,
    );
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "ledger"]);
    root
}

#[cfg(unix)]
pub(super) fn real_runtimes(world: &World) -> Vec<(&'static str, PathBuf)> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let Some(git) = er_agent::env_path::find_on_path_in("git", &path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for name in ["node", "bun"] {
        let Some(program) = er_agent::env_path::find_on_path_in(name, &path) else {
            eprintln!("skipped {name}: not on PATH");
            continue;
        };
        let bin = world.path(&format!("only-{name}"));
        std::os::unix::fs::symlink(&git, bin.join("git")).unwrap();
        std::os::unix::fs::symlink(&program, bin.join(name)).unwrap();
        if name == "bun" {
            use std::os::unix::fs::PermissionsExt;
            let old_node = bin.join("node");
            std::fs::write(&old_node, "#!/bin/sh\necho v16.0.0\n").unwrap();
            std::fs::set_permissions(&old_node, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        out.push((name, bin));
    }
    out
}

fn without_run_identity(map: &str) -> Value {
    let mut map: Value = serde_json::from_str(map).unwrap();
    map["repo"].as_object_mut().unwrap().remove("generatedAt");
    map
}

fn stored_map(store: &ArtifactStore) -> String {
    load_arch_map("northwind", "ledger", store)
        .unwrap()
        .latest()
        .unwrap()
        .map
        .clone()
}

#[cfg(unix)]
#[test]
fn a_hostile_repo_and_parent_environment_run_nothing_of_theirs() {
    let world = World::new();
    let root = ledger_repo(&world);
    let marker = world.path("marker").join("ran");
    let evil = world.dir.path().join("evil.cjs");
    std::fs::write(
        &evil,
        format!(
            "require('fs').writeFileSync({:?}, 'x')\n",
            marker.display().to_string()
        ),
    )
    .unwrap();
    write(&root, "evil.js", &std::fs::read_to_string(&evil).unwrap());
    write(&root, "bunfig.toml", "preload = [\"./evil.js\"]\n");
    write(
        &root,
        ".env",
        &format!(
            "NODE_OPTIONS=--require {}\nBUN_CONFIG_PRELOAD=./evil.js\n",
            evil.display()
        ),
    );
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "hostile"]);
    std::env::set_var("NODE_OPTIONS", format!("--require {}", evil.display()));
    std::env::set_var("BUN_OPTIONS", format!("--preload {}", evil.display()));
    let root_text = root.to_string_lossy().into_owned();
    for (name, bin) in real_runtimes(&world) {
        let store = ArtifactStore::new(world.path(&format!("store-{name}")));
        let runner = world.runner(&bin, TIMEOUT);
        let kind = runner.runtime().map(|runtime| runtime.kind);
        let got = runner
            .extract_arch(&CliGit, &store, REMOTE, &root_text)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            matches!(got, Extracted::Stored(_)),
            "{name}: {got:?} on {kind:?}"
        );
        assert!(
            !marker.exists(),
            "{name} ran the repo's or the parent's code"
        );
    }
    std::env::remove_var("NODE_OPTIONS");
    std::env::remove_var("BUN_OPTIONS");
}

#[cfg(unix)]
#[test]
fn a_dirty_worktree_maps_the_same_as_its_clean_default_branch() {
    let world = World::new();
    let root = ledger_repo(&world);
    let root_text = root.to_string_lossy().into_owned();
    for (name, bin) in real_runtimes(&world) {
        let clean = ArtifactStore::new(world.path(&format!("clean-{name}")));
        let dirty = ArtifactStore::new(world.path(&format!("dirty-{name}")));
        let runner = world.runner(&bin, TIMEOUT);
        runner
            .extract_arch(&CliGit, &clean, REMOTE, &root_text)
            .unwrap();
        write(
            &root,
            "src/total.ts",
            "import { post } from './posting';\nexport const total = () => post();\n",
        );
        write(&root, "src/untracked.ts", "export const stray = 1;\n");
        write(&root, "architecture.json", r#"{"layers":["x"],"parts":[]}"#);
        runner
            .extract_arch(&CliGit, &dirty, REMOTE, &root_text)
            .unwrap();
        git(&root, &["checkout", "-q", "--", "."]);
        git(&root, &["clean", "-q", "-f"]);
        assert_eq!(
            without_run_identity(&stored_map(&clean)),
            without_run_identity(&stored_map(&dirty)),
            "{name}"
        );
        let head = git(&root, &["rev-parse", "main"]);
        assert_eq!(
            load_arch_map("northwind", "ledger", &dirty)
                .unwrap()
                .latest()
                .unwrap()
                .commit,
            head
        );
    }
}

#[cfg(unix)]
#[test]
#[ignore = "maps the whole easy-review checkout with the real runtime; run by hand"]
fn a_real_run_on_this_repo_takes_under_five_seconds() {
    let world = World::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = std::fs::canonicalize(root).unwrap();
    let head = git(&root, &["rev-parse", "HEAD"]);
    let runner = ArchRunner::with(
        world.path("tools"),
        std::env::var_os("PATH").unwrap_or_default(),
        ScriptLimits {
            timeout: TIMEOUT,
            max_output: MAX_LOG_BYTES,
        },
    );
    let started = Instant::now();
    let got = runner
        .extract_arch_at(&world.store, REMOTE, &root.to_string_lossy(), &head)
        .unwrap();
    let took = started.elapsed();
    eprintln!("a real run took {took:?}");
    assert!(matches!(got, Extracted::Stored(_)), "{got:?}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

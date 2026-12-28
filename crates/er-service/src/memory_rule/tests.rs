use super::*;
use crate::agent_jobs::memory_condense::tests::seed_prs;
use er_store::kinds::memory::update_memory;

const OWNER: &str = "northwind";
const REPO: &str = "ledger";

fn memory_file(dir: &std::path::Path) -> std::path::PathBuf {
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == "memory.json") {
                return path;
            }
        }
    }
    panic!("no memory.json under {}", dir.display());
}

#[test]
fn the_rule_writes_at_three_dismissals_and_not_at_two() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_prs(&store, &[3, 5]);
    assert_eq!(run(&store, OWNER, REPO).unwrap(), RuleOutcome::default());
    assert!(er_store::kinds::memory::load_memory(OWNER, REPO, &store).is_none());

    seed_prs(&store, &[8]);
    let outcome = run(&store, OWNER, REPO).unwrap();
    assert_eq!(outcome.created, vec!["Unchecked overflow".to_string()]);
    assert!(notice(&outcome).is_some());
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert_eq!(memory.entries.len(), 1);
    assert!(!memory.entries[0].enabled);
}

#[test]
fn a_second_run_with_nothing_new_leaves_the_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_prs(&store, &[3, 5, 8]);
    run(&store, OWNER, REPO).unwrap();
    let path = memory_file(dir.path());
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let again = run(&store, OWNER, REPO).unwrap();
    assert_eq!(again, RuleOutcome::default());
    assert!(notice(&again).is_none());
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn the_rule_never_touches_an_edited_entry_or_changes_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_prs(&store, &[3, 5, 8]);
    run(&store, OWNER, REPO).unwrap();
    update_memory(OWNER, REPO, &store, |entries| entries[0].enabled = true).unwrap();
    seed_prs(&store, &[13]);
    let changed = run(&store, OWNER, REPO).unwrap();
    assert_eq!(changed.changed, 1);
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert!(memory.entries[0].enabled);
    assert!(memory.entries[0].text.contains("dismissed 4 times"));

    update_memory(OWNER, REPO, &store, |entries| {
        entries[0].edited = true;
        entries[0].text = "mine".to_string();
    })
    .unwrap();
    seed_prs(&store, &[21]);
    assert_eq!(run(&store, OWNER, REPO).unwrap(), RuleOutcome::default());
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert_eq!(memory.entries[0].text, "mine");
    assert!(memory.entries[0].enabled);
}

#[test]
fn only_wrong_and_does_not_matter_dismissals_start_the_rule() {
    assert!(learns_from(DispositionKind::Wrong));
    assert!(learns_from(DispositionKind::DoesNotMatter));
    assert!(!learns_from(DispositionKind::Intentional));
    assert!(!learns_from(DispositionKind::Fixed));
}

#[test]
fn a_learned_rule_is_journaled_as_waiting_and_a_rerun_adds_nothing() {
    use er_core::activity::{ActivityArea, ActivityResult, ActivityTrigger};
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed_prs(&store, &[3, 5, 8]);
    let learned = learn(&store, OWNER, REPO, &Authors::default()).unwrap();
    assert!(learned.missed.is_none());
    learn(&store, OWNER, REPO, &Authors::default()).unwrap();
    let entry = crate::activity::tests::only_entry(&store, OWNER, REPO);
    assert_eq!(entry.area, ActivityArea::Memory);
    assert_eq!(entry.change.kind, "memory_added");
    assert_eq!(
        entry.trigger,
        ActivityTrigger::User {
            action: "dismiss_finding".into()
        }
    );
    assert_eq!(entry.result, ActivityResult::Waiting);
}

#[test]
fn a_burst_of_dismissals_runs_one_more_learn_pass_not_one_each() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    let learning: &'static Learning = Box::leak(Box::default());
    let passes = Arc::new(AtomicUsize::new(0));
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let pass = {
        let passes = Arc::clone(&passes);
        let gate = Arc::clone(&gate);
        move |tx: &Sender<ActorMsg>| {
            if passes.fetch_add(1, Ordering::SeqCst) == 0 {
                let _ = gate.lock().unwrap().recv();
            }
            let _ = tx.send(ActorMsg::Notice("learned".into()));
        }
    };
    let (first, first_heard) = std::sync::mpsc::channel();
    learning.run("northwind/ledger".into(), first, pass.clone());
    let deadline = Instant::now() + Duration::from_secs(30);
    while passes.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline, "the first pass never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut last_heard = None;
    for _ in 0..5 {
        let (tx, heard) = std::sync::mpsc::channel();
        learning.run("northwind/ledger".into(), tx, pass.clone());
        last_heard = Some(heard);
    }
    release.send(()).unwrap();

    let last_heard = last_heard.unwrap();
    assert!(matches!(
        first_heard.recv_timeout(Duration::from_secs(30)),
        Ok(ActorMsg::Notice(_))
    ));
    assert!(matches!(
        last_heard.recv_timeout(Duration::from_secs(30)),
        Ok(ActorMsg::Notice(_))
    ));
    while learning.lock().contains_key("northwind/ledger") {
        assert!(Instant::now() < deadline, "the learn never settled");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(passes.load(Ordering::SeqCst), 2);

    let (after, after_heard) = std::sync::mpsc::channel();
    learning.run("northwind/ledger".into(), after, pass);
    assert!(after_heard.recv_timeout(Duration::from_secs(30)).is_ok());
    assert_eq!(passes.load(Ordering::SeqCst), 3);
}

#[test]
fn a_dismissal_queued_during_a_panicking_pass_still_gets_its_pass() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    let learning: &'static Learning = Box::leak(Box::default());
    let passes = Arc::new(AtomicUsize::new(0));
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let pass = {
        let passes = Arc::clone(&passes);
        let gate = Arc::clone(&gate);
        move |tx: &Sender<ActorMsg>| {
            if passes.fetch_add(1, Ordering::SeqCst) == 0 {
                let _ = gate.lock().unwrap_or_else(PoisonError::into_inner).recv();
                panic!("the first learn pass fails");
            }
            let _ = tx.send(ActorMsg::Notice("learned".into()));
        }
    };
    let (first, _first_heard) = std::sync::mpsc::channel();
    learning.run("northwind/ledger".into(), first, pass.clone());
    let deadline = Instant::now() + Duration::from_secs(30);
    while passes.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline, "the first pass never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    let (queued, queued_heard) = std::sync::mpsc::channel();
    learning.run("northwind/ledger".into(), queued, pass);
    release.send(()).unwrap_or_default();

    assert!(matches!(
        queued_heard.recv_timeout(Duration::from_secs(30)),
        Ok(ActorMsg::Notice(_))
    ));
    while learning.lock().contains_key("northwind/ledger") {
        assert!(Instant::now() < deadline, "the learn never settled");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(passes.load(Ordering::SeqCst), 2);
}

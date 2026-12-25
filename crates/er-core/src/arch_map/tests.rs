use super::*;

const DECLARED: &str = include_str!("../arch/fixtures/declared.er-arch.json");
const COMMIT: &str = "30421de83db04381dd90cdb69cb73525538d66dc";
const AT: &str = "2026-12-25T00:00:00Z";

fn run(commit: &str, extractor: &str) -> ArchRun {
    let mut map: Value = serde_json::from_str(DECLARED).unwrap();
    map["repo"]["commit"] = Value::from(commit);
    map["extractor"]["sha"] = Value::from(extractor);
    ArchRun::parse(&map.to_string(), ArchSource::Extract, AT.to_string()).unwrap()
}

fn commit(n: u8) -> String {
    format!("{n:x}").repeat(40).chars().take(40).collect()
}

#[test]
fn a_run_takes_its_key_from_the_map() {
    let run = ArchRun::parse(DECLARED, ArchSource::Import, AT.to_string()).unwrap();
    assert_eq!(run.commit, COMMIT);
    assert_eq!(run.extractor, "d44e4bdc99");
    assert_eq!(run.source, ArchSource::Import);
    assert_eq!(run.warnings, 0);
    let back: Value = serde_json::from_str(&run.map).unwrap();
    assert_eq!(back["format"], FORMAT);
}

#[test]
fn a_map_of_another_format_is_refused() {
    let mut map: Value = serde_json::from_str(DECLARED).unwrap();
    map["format"] = Value::from("er-arch/2");
    let refused = ArchRun::parse(&map.to_string(), ArchSource::Extract, AT.to_string());
    assert_eq!(refused, Err(ArchMapError::Format));
    let not_json = ArchRun::parse("{", ArchSource::Extract, AT.to_string());
    assert!(matches!(not_json, Err(ArchMapError::Json(_))));
}

#[test]
fn a_map_without_a_commit_or_an_extractor_is_refused() {
    let mut map: Value = serde_json::from_str(DECLARED).unwrap();
    map["repo"]["commit"] = Value::from("uncommitted");
    let refused = ArchRun::parse(&map.to_string(), ArchSource::Extract, AT.to_string());
    assert_eq!(refused, Err(ArchMapError::NoCommit));
    let mut map: Value = serde_json::from_str(DECLARED).unwrap();
    map["extractor"]["sha"] = Value::from("two words");
    let refused = ArchRun::parse(&map.to_string(), ArchSource::Extract, AT.to_string());
    assert_eq!(refused, Err(ArchMapError::NoExtractor));
}

#[test]
fn a_run_of_another_commit_than_asked_is_refused() {
    let held = run(COMMIT, "d44e4bdc99");
    assert!(held.clone().expect_commit(COMMIT).is_ok());
    assert!(matches!(
        held.expect_commit(&commit(1)),
        Err(ArchMapError::WrongCommit { .. })
    ));
}

#[test]
fn warnings_are_counted() {
    let mut map: Value = serde_json::from_str(DECLARED).unwrap();
    map["warnings"] = serde_json::json!(["one", "two"]);
    let run = ArchRun::parse(&map.to_string(), ArchSource::Extract, AT.to_string()).unwrap();
    assert_eq!(run.warnings, 2);
}

#[test]
fn the_cache_keeps_the_newest_four_runs_by_commit_and_extractor() {
    let mut cache = ArchMapCache::empty("northwind/ledger");
    for n in 1..=5 {
        cache.put(run(&commit(n), "aaaa"));
    }
    assert_eq!(cache.runs.len(), MAX_RUNS);
    assert!(cache.find(&commit(1), "aaaa").is_none());
    assert_eq!(cache.latest().unwrap().commit, commit(5));
    cache.put(run(&commit(3), "aaaa"));
    assert_eq!(cache.runs.len(), MAX_RUNS);
    assert_eq!(cache.latest().unwrap().commit, commit(3));
    cache.put(run(&commit(3), "bbbb"));
    assert_eq!(cache.runs.len(), MAX_RUNS);
    assert!(cache.find(&commit(3), "aaaa").is_some());
    assert!(cache.find(&commit(3), "bbbb").is_some());
}

#[test]
fn the_cache_drops_old_runs_to_stay_under_its_byte_limit() {
    let mut cache = ArchMapCache::empty("northwind/ledger");
    let big = |n| ArchRun {
        map: "x".repeat(MAX_CACHE_BYTES / 3),
        ..run(&commit(n), "aaaa")
    };
    for n in 1..=4 {
        cache.put(big(n));
    }
    assert!(cache.stored_bytes() <= MAX_CACHE_BYTES);
    assert_eq!(cache.runs.len(), 2);
    assert_eq!(cache.latest().unwrap().commit, commit(4));
    let mut alone = ArchMapCache::empty("northwind/ledger");
    alone.put(ArchRun {
        map: "x".repeat(MAX_CACHE_BYTES + 1),
        ..run(&commit(1), "aaaa")
    });
    assert_eq!(alone.runs.len(), 1);
}

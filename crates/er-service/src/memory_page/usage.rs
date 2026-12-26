use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use er_core::activity::ActivityJournal;
use er_core::clock::{now_epoch_secs, parse_rfc3339_secs};
use er_store::kinds::activity::{journal_key, read_journal};
use er_store::layout::{path_fingerprint, FileFingerprint};
use er_store::ArtifactStore;

const WINDOW_SECS: i64 = 30 * 24 * 60 * 60;
const HELD_JOURNALS: usize = 16;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Reads {
    times: Vec<i64>,
    last: Option<(i64, String)>,
}

pub(crate) type ReadsById = BTreeMap<String, Reads>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Usage<'a> {
    pub(crate) used_30d: u64,
    pub(crate) last_used: Option<&'a str>,
}

type Held = (Option<FileFingerprint>, Option<Arc<ReadsById>>);

static HELD: Mutex<BTreeMap<PathBuf, Held>> = Mutex::new(BTreeMap::new());

pub(crate) fn reads_by_id(journal: &ActivityJournal) -> ReadsById {
    let mut by_id = ReadsById::new();
    for tally in journal.tallies() {
        let Some(at) = parse_rfc3339_secs(&tally.at) else {
            continue;
        };
        for id in &tally.memory {
            let held = by_id.entry(id.clone()).or_default();
            held.times.push(at);
            if held.last.as_ref().is_none_or(|(last, _)| at > *last) {
                held.last = Some((at, tally.at.clone()));
            }
        }
    }
    by_id
}

pub(crate) fn usage_at<'a>(reads: &'a ReadsById, id: &str, now: i64) -> Usage<'a> {
    let Some(held) = reads.get(id) else {
        return Usage {
            used_30d: 0,
            last_used: None,
        };
    };
    let used = held
        .times
        .iter()
        .filter(|at| now.saturating_sub(**at) <= WINDOW_SECS)
        .count();
    Usage {
        used_30d: u64::try_from(used).unwrap_or(u64::MAX),
        last_used: held.last.as_ref().map(|(_, at)| at.as_str()),
    }
}

pub(crate) fn now() -> i64 {
    i64::try_from(now_epoch_secs()).unwrap_or(i64::MAX)
}

pub(crate) fn journal_reads(
    store: &ArtifactStore,
    owner: &str,
    repo: &str,
) -> Option<Arc<ReadsById>> {
    let path = store.path(&journal_key(owner, repo).ok()?);
    let mark = path_fingerprint(&path);
    if let Some((held_mark, reads)) = HELD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&path)
    {
        if *held_mark == mark && mark.is_some() {
            return reads.clone();
        }
    }
    let reads = match read_journal(owner, repo, store) {
        Ok(journal) => Some(Arc::new(
            journal.as_ref().map(reads_by_id).unwrap_or_default(),
        )),
        Err(_) => None,
    };
    let mut held = HELD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if held.len() >= HELD_JOURNALS && !held.contains_key(&path) {
        held.clear();
    }
    held.insert(path, (mark, reads.clone()));
    reads
}

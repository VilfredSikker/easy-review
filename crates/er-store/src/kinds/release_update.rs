use anyhow::{anyhow, Result};
use std::time::Duration;

use crate::Loaded;
use er_core::release_update::CheckCache;
pub use er_core::release_update::LatestRelease;

pub fn load_cached_release(ttl: Duration) -> Option<LatestRelease> {
    let key = crate::layout::app_key::<CheckCache>().ok()?;
    let cache = match crate::layout::store().read(&key).ok()? {
        Loaded::Found(stored) => stored.value,
        Loaded::Absent | Loaded::Unreadable(_) => return None,
    };
    (er_core::clock::now_epoch_secs().saturating_sub(cache.checked_at_unix) < ttl.as_secs())
        .then_some(cache.release)
}

pub fn save_cached_release(release: &LatestRelease) -> Result<()> {
    let key = crate::layout::app_key::<CheckCache>()?;
    let cache = CheckCache {
        checked_at_unix: er_core::clock::now_epoch_secs(),
        release: release.clone(),
    };
    crate::layout::store()
        .write(&key, &cache)
        .map_err(|error| anyhow!("save update check: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::release_update::CHECK_TTL;

    fn with_store<F: FnOnce(&std::path::Path) -> R, R>(f: F) -> R {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || f(dir.path()))
    }

    #[test]
    fn cache_round_trips_and_expires() {
        with_store(|_| {
            let rel = LatestRelease {
                tag: "v0.5.9".into(),
                html_url: "https://x".into(),
            };
            save_cached_release(&rel).unwrap();
            assert_eq!(load_cached_release(CHECK_TTL), Some(rel));
            assert_eq!(load_cached_release(Duration::ZERO), None);
        });
    }

    #[test]
    fn update_check_ttl_respected_through_store() {
        with_store(|_| {
            let fresh = LatestRelease {
                tag: "v1".into(),
                html_url: "https://x".into(),
            };
            save_cached_release(&fresh).unwrap();
            assert_eq!(load_cached_release(CHECK_TTL), Some(fresh));

            let path = crate::layout::app_path::<CheckCache>().expect("record path");
            std::fs::write(
                &path,
                r#"{"kind":"update-check","version":1,"diff_hash":null,"producer":"host","written_at":"2026-01-01T00:00:00Z","payload":{"checked_at_unix":0,"release":{"tag":"v1","html_url":"https://x"}}}"#,
            )
            .unwrap();
            assert_eq!(load_cached_release(CHECK_TTL), None);
        });
    }

    #[test]
    #[expect(
        clippy::excessive_nesting,
        reason = "each writer thread scopes its own storage root"
    )]
    fn concurrent_cache_saves_never_leave_a_torn_file() {
        with_store(|root| {
            let rel = LatestRelease {
                tag: format!("v0.5.9-{}", "x".repeat(256 * 1024)),
                html_url: "https://x".into(),
            };
            save_cached_release(&rel).unwrap();
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let root = root.to_path_buf();
            let writers: Vec<_> = (0..4)
                .map(|_| {
                    let (rel, stop, root) = (rel.clone(), stop.clone(), root.clone());
                    std::thread::spawn(move || {
                        crate::root::with_test_storage_root(&root, || {
                            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                                save_cached_release(&rel).unwrap();
                            }
                        });
                    })
                })
                .collect();
            for _ in 0..200 {
                assert_eq!(load_cached_release(CHECK_TTL).as_ref(), Some(&rel));
            }
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            for w in writers {
                w.join().unwrap();
            }
            let names: Vec<String> = std::fs::read_dir(root.join("app"))
                .unwrap()
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            assert!(
                !names.iter().any(|name| name.contains(".tmp")),
                "staged temp files left behind: {names:?}"
            );
            assert!(
                names.iter().any(|name| name == "update-check.json"),
                "{names:?}"
            );
        });
    }
}

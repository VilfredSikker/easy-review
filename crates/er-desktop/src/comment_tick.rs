use std::collections::HashMap;
use std::time::Instant;

pub type Synced = HashMap<(String, String, u64), (String, Instant)>;

pub type Ticked = (
    (String, String, u64),
    Result<er_service::Reply, er_service::WorkspaceError>,
);

pub fn spawn(state: crate::state::DesktopState) {
    std::thread::spawn(move || {
        let signals = crate::cadence::shared();
        let mut synced = Synced::new();
        let mut regains = signals.regains();
        let mut pace = crate::cadence::Pace::new(std::time::Duration::from_secs(45));
        loop {
            signals.sleep_paced(&mut regains, &mut pace);
            let Some(cadence) = signals.current() else {
                continue;
            };
            pace.follow(cadence.comments);
            match tick(&state, &mut synced, cadence.comments) {
                Some((_, Err(e))) => {
                    log::error!("github comment sync failed: {e}");
                    pace.failed();
                }
                Some((_, Ok(_))) => pace.succeeded(),
                None => {}
            }
        }
    });
}

pub fn tick(
    state: &crate::state::DesktopState,
    synced: &mut Synced,
    ttl: std::time::Duration,
) -> Option<Ticked> {
    let desktop = state;
    let tabs = desktop.service.registry().tabs_view();
    let entry = tabs.active_entry()?;
    let pr = crate::resources::pr::status_key(desktop, entry.key)?;
    let content = desktop.service.tab_content(entry.key, &entry.descriptor)?;
    let head_oid = cached_head_oid(desktop.app_owner.pr_cache(), &pr.0, &pr.1, pr.2);
    let now = Instant::now();
    if comment_sync_recently_synced(synced.get(&pr), &head_oid, now, ttl) {
        return None;
    }
    let sent = desktop.service.send_and_wait(
        &crate::service::actor_key(&entry.descriptor),
        er_service::Command::SyncGithubComments {
            context: content.context.clone(),
            source: er_service::SyncSource::Background {
                head_oid: Some(head_oid.clone()).filter(|oid| !oid.is_empty()),
            },
        },
    );
    if sent.is_ok() {
        synced.insert(pr.clone(), (head_oid, Instant::now()));
    }
    Some((pr, sent))
}

pub fn cached_head_oid(
    pr_cache: &er_service::app_records::pr_cache::PrCacheMap,
    owner: &str,
    repo: &str,
    number: u64,
) -> String {
    pr_cache
        .lock()
        .ok()
        .and_then(|cache| {
            cache
                .get(&format!("{owner}/{repo}"))
                .and_then(|prs| prs.iter().find(|p| p.number == number))
                .map(|p| p.head_oid.clone())
        })
        .unwrap_or_default()
}

// ADR 0127
pub fn comment_sync_recently_synced(
    last_entry: Option<&(String, std::time::Instant)>,
    head_oid: &str,
    now: std::time::Instant,
    ttl: std::time::Duration,
) -> bool {
    !head_oid.is_empty()
        && last_entry.is_some_and(|(last_oid, last_at)| {
            last_oid == head_oid && now.saturating_duration_since(*last_at) < ttl
        })
}

use std::sync::atomic::{AtomicU64, Ordering};

use er_protocol::{Notice, NoticeLevel};

pub const NOTICE_EVENT: &str = "er://notice";

static SEQ: AtomicU64 = AtomicU64::new(0);

pub fn notice(level: NoticeLevel, message: String) -> Notice {
    Notice {
        seq: SEQ.fetch_add(1, Ordering::Relaxed) + 1,
        level,
        message,
        long: false,
    }
}

pub fn tell(desktop: &crate::state::DesktopState, message: String, long: bool) {
    send(desktop, engine_notice(message, long));
}

pub fn tell_error(desktop: &crate::state::DesktopState, message: String) {
    send(desktop, notice(NoticeLevel::Error, message));
}

fn send(desktop: &crate::state::DesktopState, notice: Notice) {
    let handle = desktop
        .tauri_app_handle
        .lock()
        .ok()
        .and_then(|handle| handle.clone());
    match handle {
        Some(handle) => emit(&handle, &notice),
        None => {
            #[cfg(test)]
            told_on(desktop, &notice.message);
            log::info!("{}", notice.message);
        }
    }
}

pub fn rate_limit_message(block: er_service::front_end::github::RateBlock) -> String {
    format!(
        "{} Background GitHub refreshes are paused until then.",
        block.error()
    )
}

pub fn tell_rate_limits(desktop: &crate::state::DesktopState) {
    let desktop = desktop.clone();
    er_service::front_end::github::on_rate_limit(move |block| {
        tell_error(&desktop, rate_limit_message(block));
    });
}

/// What `tell` sent with no window up, by the state it was told on (its
/// handle's address, which every clone of the state shares).
#[cfg(test)]
static TOLD: std::sync::Mutex<Vec<(usize, String)>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn told_key(desktop: &crate::state::DesktopState) -> usize {
    std::sync::Arc::as_ptr(&desktop.tauri_app_handle) as usize
}

#[cfg(test)]
fn told_on(desktop: &crate::state::DesktopState, message: &str) {
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    told.push((told_key(desktop), message.to_string()));
}

#[cfg(test)]
pub fn told(desktop: &crate::state::DesktopState) -> Vec<String> {
    let key = told_key(desktop);
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    let (mine, rest) = std::mem::take(&mut *told)
        .into_iter()
        .partition(|(at, _)| *at == key);
    *told = rest;
    mine.into_iter().map(|(_, message)| message).collect()
}

/// An engine notification as a notice, with the level the page gave it when
/// it read the snapshot: an error by its wording, otherwise a success, and
/// a long dwell only for a success.
pub fn engine_notice(message: String, long: bool) -> Notice {
    let lower = message.to_lowercase();
    let failed = ["failed", "error", "invalid", "not found", "cannot", "no "]
        .iter()
        .any(|word| lower.contains(word));
    let level = if failed {
        NoticeLevel::Error
    } else {
        NoticeLevel::Success
    };
    Notice {
        long: long && !failed,
        ..notice(level, message)
    }
}

pub fn emit(handle: &tauri::AppHandle, notice: &Notice) {
    use tauri::Emitter;
    if let Err(e) = handle.emit(NOTICE_EVENT, notice) {
        log::warn!("notice emit failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The UI's notice feed drops a seq it has seen, so a repeat hides every later notice.
    #[test]
    fn each_notice_gets_a_higher_seq_than_the_last() {
        let first = notice(NoticeLevel::Info, "first".to_owned());
        let second = notice(NoticeLevel::Error, "second".to_owned());
        assert!(
            second.seq > first.seq,
            "seq did not rise: {} then {}",
            first.seq,
            second.seq
        );
    }

    #[test]
    fn a_rate_limit_notice_names_the_reset_or_says_a_minute() {
        let unknown = er_service::front_end::github::RateBlock {
            until_epoch_secs: 1_000,
            reset_known: false,
        };
        assert_eq!(
            rate_limit_message(unknown),
            "GitHub rate limit reached, try again in about a minute. \
             Background GitHub refreshes are paused until then."
        );
        let known = er_service::front_end::github::RateBlock {
            until_epoch_secs: 1_000,
            reset_known: true,
        };
        assert!(
            rate_limit_message(known).starts_with("GitHub rate limit reached, resets at "),
            "{}",
            rate_limit_message(known)
        );
    }

    #[test]
    fn an_engine_notification_keeps_its_toast() {
        let failed = engine_notice("Review failed: no provider".to_owned(), true);
        assert_eq!((failed.level, failed.long), (NoticeLevel::Error, false));
        let started = engine_notice("AI review started".to_owned(), true);
        assert_eq!((started.level, started.long), (NoticeLevel::Success, true));
    }
}

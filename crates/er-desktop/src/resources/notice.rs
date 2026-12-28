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

pub fn tell_info(desktop: &crate::state::DesktopState, message: String) {
    send(desktop, notice(NoticeLevel::Info, message));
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
            crate::dev_log::startup_record(log::Level::Info, notice.message);
        }
    }
}

pub fn rate_limit_message(
    block: er_service::front_end::github::RateBlock,
    now_secs: u64,
) -> String {
    if block.reset_known {
        return format!(
            "{} Background GitHub refreshes are paused until then.",
            block.error()
        );
    }
    let minutes = block
        .until_epoch_secs
        .saturating_sub(now_secs)
        .div_ceil(60)
        .max(1);
    let unit = if minutes == 1 { "minute" } else { "minutes" };
    let why = match block.kind {
        er_service::front_end::github::RateKind::SlowDown => "GitHub asked er to slow down.",
        _ => "GitHub rate limit reached.",
    };
    format!("{why} Background GitHub refreshes are paused for about {minutes} {unit}.")
}

pub fn tell_rate_limits(desktop: &crate::state::DesktopState) {
    let desktop = desktop.clone();
    er_service::front_end::github::on_rate_limit(move |block| {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let message = rate_limit_message(block, now_secs);
        log::warn!(
            "[er-github] {message} Top gh calls this hour: {}",
            er_service::front_end::github::usage_top(8)
        );
        tell_error(&desktop, message);
    });
}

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

pub fn task_notice(message: String, long: bool, level: Option<NoticeLevel>) -> Notice {
    match level {
        Some(level) => Notice {
            long,
            ..notice(level, message)
        },
        None => engine_notice(message, long),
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
    fn a_rate_limit_notice_names_the_reset_or_the_held_minutes() {
        let unknown = |until_epoch_secs| er_service::front_end::github::RateBlock {
            until_epoch_secs,
            reset_known: false,
            kind: er_service::front_end::github::RateKind::Exhausted,
        };
        assert_eq!(
            rate_limit_message(unknown(1_060), 1_000),
            "GitHub rate limit reached. Background GitHub refreshes are paused for about 1 minute."
        );
        assert_eq!(
            rate_limit_message(unknown(1_000 + 3_900), 1_000),
            "GitHub rate limit reached. Background GitHub refreshes are paused for about 65 minutes."
        );
        let known = er_service::front_end::github::RateBlock {
            until_epoch_secs: 1_000,
            reset_known: true,
            kind: er_service::front_end::github::RateKind::Exhausted,
        };
        assert!(
            rate_limit_message(known, 900).starts_with("GitHub rate limit reached, resets at "),
            "{}",
            rate_limit_message(known, 900)
        );
    }

    #[test]
    fn a_slow_down_notice_says_github_asked_and_gives_the_retry_time() {
        let slow = |until_epoch_secs, reset_known| er_service::front_end::github::RateBlock {
            until_epoch_secs,
            reset_known,
            kind: er_service::front_end::github::RateKind::SlowDown,
        };
        let known = rate_limit_message(slow(1_030, true), 1_000);
        assert!(
            known.starts_with("GitHub asked er to slow down, try again after ")
                && known.ends_with(" Background GitHub refreshes are paused until then."),
            "{known}"
        );
        assert_eq!(
            rate_limit_message(slow(1_120, false), 1_000),
            "GitHub asked er to slow down. Background GitHub refreshes are paused for about 2 minutes."
        );
    }

    #[test]
    fn an_engine_notification_keeps_its_toast() {
        let failed = engine_notice("Review failed: no provider".to_owned(), true);
        assert_eq!((failed.level, failed.long), (NoticeLevel::Error, false));
        let started = engine_notice("AI review started".to_owned(), true);
        assert_eq!((started.level, started.long), (NoticeLevel::Success, true));
    }

    #[test]
    fn a_task_notice_with_a_level_keeps_it_whatever_its_words_say() {
        let finished =
            "Review flow for fix-error-handling (branch) finished with no candidates to verify.";
        assert_eq!(
            engine_notice(finished.to_owned(), true).level,
            NoticeLevel::Error
        );
        let told = task_notice(finished.to_owned(), true, Some(NoticeLevel::Success));
        assert_eq!((told.level, told.long), (NoticeLevel::Success, true));
        let failed = task_notice(
            "Review flow cleanup is still pending".to_owned(),
            true,
            Some(NoticeLevel::Error),
        );
        assert_eq!((failed.level, failed.long), (NoticeLevel::Error, true));
        let guessed = task_notice("Review failed: no provider".to_owned(), true, None);
        assert_eq!((guessed.level, guessed.long), (NoticeLevel::Error, false));
    }
}

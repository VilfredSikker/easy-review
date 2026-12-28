use std::sync::Mutex;

use er_service::front_end::dev_log as engine;

pub use engine::{enabled, shows_all, GROUP_APP, GROUP_ARENA, GROUP_PROFILE};

pub fn init() {
    let mut args: Vec<String> = std::env::args().collect();
    let groups = engine::parse_env_and_args(&mut args);
    engine::init_filter(groups);
    if !shows_all() {
        eprintln!(
            "er-desktop: dev log filter active (ER_LOG={})",
            std::env::var("ER_LOG").unwrap_or_default()
        );
    }
}

pub fn filter_groups() -> Option<Vec<String>> {
    if shows_all() {
        return None;
    }
    std::env::var("ER_LOG")
        .ok()
        .map(|s| {
            s.split(',')
                .map(|p| p.trim().to_ascii_lowercase())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
}

pub fn enabled_for_log_target(target: &str) -> bool {
    enabled(log_target_group(target))
}

// ADR 0183
fn log_target_group(target: &str) -> &'static str {
    if target.starts_with("er.arena") {
        return GROUP_ARENA;
    }
    if target.starts_with("er.profile") || target.contains("profile_log") {
        return GROUP_PROFILE;
    }
    GROUP_APP
}

static HELD_BEFORE_THE_LOGGER: Mutex<Vec<(log::Level, String)>> = Mutex::new(Vec::new());

// ADR 0183
pub fn startup_record(level: log::Level, message: String) {
    if log::max_level() != log::LevelFilter::Off {
        log::log!(level, "{message}");
        return;
    }
    eprintln!("er-desktop: {message}");
    if let Ok(mut held) = HELD_BEFORE_THE_LOGGER.lock() {
        held.push((level, message));
    }
}

fn take_startup_records() -> Vec<(log::Level, String)> {
    HELD_BEFORE_THE_LOGGER
        .lock()
        .map(|mut held| std::mem::take(&mut *held))
        .unwrap_or_default()
}

pub fn replay_startup_records() {
    for (level, message) in take_startup_records() {
        log::log!(level, "{message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_made_before_any_logger_is_held_for_the_replay() {
        assert_eq!(log::max_level(), log::LevelFilter::Off);
        startup_record(log::Level::Warn, "the PR cache did not load".into());
        let held = take_startup_records();
        let wanted = (log::Level::Warn, "the PR cache did not load".to_string());
        assert!(held.contains(&wanted), "{held:?}");
        assert!(!take_startup_records().contains(&wanted));
    }

    #[test]
    fn profile_target_maps_to_the_profile_group() {
        assert_eq!(log_target_group("er.profile"), GROUP_PROFILE);
        assert_eq!(log_target_group("er_desktop::profile_log"), GROUP_PROFILE);
    }

    #[test]
    fn other_targets_still_fall_through_to_their_groups() {
        assert_eq!(log_target_group("er.arena"), GROUP_ARENA);
        assert_eq!(log_target_group("er_desktop::commands"), GROUP_APP);
    }
}

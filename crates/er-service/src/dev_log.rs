use std::sync::OnceLock;

static FILTER: OnceLock<Option<Vec<String>>> = OnceLock::new();

pub const GROUP_ARENA: &str = "arena";
pub const GROUP_PROFILE: &str = "profile";
pub const GROUP_APP: &str = "app";

pub fn init_filter(groups: Option<Vec<String>>) {
    let _ = FILTER.set(normalize_groups(groups));
}

pub fn shows_all() -> bool {
    matches!(FILTER.get(), Some(None))
}

pub fn enabled(group: &str) -> bool {
    enabled_in(FILTER.get(), group)
}

fn enabled_in(filter: Option<&Option<Vec<String>>>, group: &str) -> bool {
    match filter {
        None => false,
        Some(None) => true,
        Some(Some(groups)) => groups.iter().any(|g| g == group),
    }
}

pub fn arena_line(message: impl AsRef<str>) {
    if enabled(GROUP_ARENA) {
        eprintln!("[er-arena] {}", message.as_ref());
    }
}

fn normalize_groups(groups: Option<Vec<String>>) -> Option<Vec<String>> {
    let list = groups?;
    if list.is_empty() {
        return None;
    }
    let expanded: Vec<String> = list
        .into_iter()
        .flat_map(|g| {
            g.split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .collect();
    if expanded.is_empty() || expanded.iter().any(|g| g == "all" || g == "*") {
        return None;
    }
    Some(expanded)
}

pub fn parse_env_and_args(args: &mut Vec<String>) -> Option<Vec<String>> {
    let mut from_args: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].clone();
        if arg == "--logs" {
            from_args = args.get(i + 1).cloned();
            args.remove(i);
            if i < args.len() {
                args.remove(i);
            }
            continue;
        }
        if let Some(rest) = arg.strip_prefix("--logs=") {
            from_args = Some(rest.to_string());
            args.remove(i);
            continue;
        }
        i += 1;
    }

    let from_env = std::env::var("ER_LOG").ok();
    let raw = from_args.or(from_env);
    let groups = raw.map(|s| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
    });
    if let Some(ref g) = groups {
        if !g.is_empty() {
            let joined = g.join(",");
            std::env::set_var("ER_LOG", &joined);
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_all_wildcards() {
        assert!(normalize_groups(Some(vec!["*".into()])).is_none());
        assert!(normalize_groups(Some(vec!["all".into()])).is_none());
    }

    #[test]
    fn a_process_that_never_set_the_filter_logs_nothing() {
        assert!(!enabled_in(None, GROUP_ARENA));
        assert!(enabled_in(Some(&None), GROUP_ARENA));
        let arena_only = Some(vec![GROUP_ARENA.to_string()]);
        assert!(enabled_in(Some(&arena_only), GROUP_ARENA));
        assert!(!enabled_in(Some(&arena_only), GROUP_APP));
    }

    #[test]
    fn normalize_keeps_groups() {
        assert_eq!(
            normalize_groups(Some(vec!["arena".into()])),
            Some(vec!["arena".into()])
        );
    }

    #[test]
    fn a_logs_flag_is_exported_so_spawned_agents_inherit_it() {
        let _serial = er_agent::agent_slots::test_serial();
        let previous = std::env::var_os("ER_LOG");
        let mut args = vec!["er".to_string(), "--logs=arena, agent".to_string()];
        let groups = parse_env_and_args(&mut args);
        let exported = std::env::var("ER_LOG").ok();
        match previous {
            Some(value) => std::env::set_var("ER_LOG", value),
            None => std::env::remove_var("ER_LOG"),
        }

        assert_eq!(groups, Some(vec!["arena".into(), "agent".into()]));
        assert_eq!(args, vec!["er".to_string()]);
        assert_eq!(exported.as_deref(), Some("arena,agent"));
    }
}

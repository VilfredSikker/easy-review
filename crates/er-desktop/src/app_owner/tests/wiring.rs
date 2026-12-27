fn production_source(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join(path)).unwrap();
    text.split("#[cfg(test)]\nmod tests {")
        .next()
        .unwrap_or_default()
        .to_string()
}

fn sources() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from("src")];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(root.join(&dir)).unwrap() {
            let path = dir.join(entry.unwrap().file_name());
            if root.join(&path).is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && !path.components().any(|part| part.as_os_str() == "tests")
                && !path.ends_with("tests.rs")
            {
                let name = path.to_string_lossy().into_owned();
                out.push((name.clone(), production_source(&name)));
            }
        }
    }
    out
}

#[test]
fn the_projects_record_and_the_metadata_cache_each_have_one_writer() {
    for (path, text) in sources() {
        for writer in ["projects_pins::update", "ProjectsFile>()"] {
            assert!(
                !text.contains(writer),
                "{path} writes the projects record ({writer})"
            );
        }
        assert!(
            !text.contains("refresh_meta_cache"),
            "{path} writes the metadata cache"
        );
    }
}

#[test]
fn no_desktop_module_writes_the_inbox_or_projects_record() {
    let writers = [
        "inbox.json",
        "projects.json",
        "ProjectsFile>()",
        "projects_pins::update",
        "pins::pin_pr",
        "pins::unpin_pr",
        "pins::ensure_project_for_remote",
        "pins::resolve_project_for_pin",
    ];
    for (path, text) in sources() {
        let code = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"));
        for line in code {
            for writer in writers {
                assert!(!line.contains(writer), "{path} writes a record: {line}");
            }
        }
    }
}

#[test]
fn the_pr_cache_has_one_writer() {
    let writers = [
        "pr_cache::refresh_pr_cache",
        "pr_cache::patch_pr_head_oid",
        "pr_cache::merge_pr_results",
        "pr_cache::cache_pr",
        "pr_cache::forget_remote",
        "save_persisted_pr_cache",
    ];
    for (path, text) in sources() {
        for writer in writers {
            assert!(
                !text.contains(writer),
                "{path} writes the PR cache ({writer})"
            );
        }
        for line in text.lines() {
            let locks = line.contains("pr_cache") && line.contains(".lock()");
            assert!(
                !(locks && line.contains("mut ")),
                "{path} writes the PR cache: {line}"
            );
        }
    }
}

#[test]
fn the_status_cache_has_one_writer() {
    let writers = [
        ["store", "_fetched("].concat(),
        ["prune_gh", "_status_cache("].concat(),
    ];
    for (path, text) in sources() {
        for writer in &writers {
            assert!(
                !text.contains(writer.as_str()),
                "{path} writes the status cache ({writer})"
            );
        }
    }
}

#[test]
fn the_inbox_has_one_writer() {
    let writers = [
        [".add", "_item("].concat(),
        ["notified", "_item_ids"].concat(),
        ["remember", "_notification("].concat(),
        ["Inbox", "Handle"].concat(),
        ["gh_list_participating", "_notifications"].concat(),
        ["gh_pr_checks", "_remote("].concat(),
    ];
    for (path, text) in sources() {
        for writer in &writers {
            assert!(
                !text.contains(writer.as_str()),
                "{path} writes the inbox ({writer})"
            );
        }
    }
}

#[test]
fn main_registers_projects_from_the_registry() {
    let main = production_source("src/main.rs");
    for call in ["sync_projects_from_tabs", "auto_register("] {
        assert!(!main.contains(call), "{call}");
    }
    assert!(main.contains("startup::register_open_projects(&state)"));
    assert!(main.contains("startup::meta_refresh_interval(&meta_state)"));
}

#[test]
fn main_reads_the_inbox_prefs_through_startup() {
    let main = production_source("src/main.rs");
    assert!(!main.contains("clone_inbox_prefs"));
    assert_eq!(main.matches("startup::inbox_prefs(&bg_state)").count(), 2);
    assert!(main.contains("startup::flush_pending_notifications(&state)"));
    assert!(main.contains("startup::read_inbox_prefs_from_settings(&desktop)"));
}

#[test]
fn main_probes_the_pr_head_through_the_startup_target_and_the_owner() {
    let main = production_source("src/main.rs");
    assert!(main.contains("startup::pr_head_probe_target(&probe_state)"));
    assert!(!main.contains("fn pr_head_probe_target"));
    assert!(main.contains(".patch_pr_head_oid(&slug, pr_number, &oid)"));
}

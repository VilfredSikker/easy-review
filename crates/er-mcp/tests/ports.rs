//! MCP runs on er-service. It reaches `gh` and git through the `Ports` its
//! server holds, so a test can script them; its manifest names no workspace
//! crate but er-service and er-protocol; it starts no workspace actor; and it
//! leaves the projects record to the owner in er-service. These scans read
//! code with comments and test items left out.

#[path = "../../er-service/tests/support/source_scan.rs"]
mod source_scan;

use std::path::{Path, PathBuf};

use source_scan::{code_of, functions, mentions, read, rust_files};

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Every free function in er-github, or in er-engine's `github` module,
/// that builds the default handle inside: calling one bypasses the ports.
fn wrappers() -> Vec<String> {
    let mut files = rust_files(&crates().join("er-github/src"));
    files.push(crates().join("er-engine/src/github.rs"));
    let mut names: Vec<String> = files
        .iter()
        .flat_map(|file| functions(&code_of(&read(file))))
        .filter(|(_, body)| mentions(body, "default_handle") > 0)
        .map(|(name, _)| name)
        .collect();
    names.push("default_handle".to_string());
    names.sort();
    names.dedup();
    names
}

#[test]
fn mcp_reaches_gh_and_git_only_through_its_ports() {
    let wrappers = wrappers();
    for known in [
        "gh_pr_title",
        "get_pr_info",
        "gh_current_login",
        "gh_open_pr_number_for_head",
    ] {
        assert!(
            wrappers.iter().any(|name| name == known),
            "{known} is not found as a wrapper"
        );
    }
    let mut files = rust_files(&crates().join("er-mcp/src"));
    files.extend(rust_files(&crates().join("er-service/src/headless")));
    files.push(crates().join("er-service/src/headless.rs"));
    files.push(crates().join("er-engine/src/sidecar_upload.rs"));
    for file in files {
        let code = code_of(&read(&file));
        let named = |what: &str| format!("{} names {what}", file.display());
        for name in &wrappers {
            assert_eq!(mentions(&code, name), 0, "{}", named(name));
        }
        for handle in ["CliGitHub", "CliGit"] {
            assert_eq!(mentions(&code, handle), 0, "{}", named(handle));
        }
        let allowed = usize::from(file.ends_with("er-mcp/src/server.rs"));
        assert!(
            code.matches("Ports::cli()").count() <= allowed,
            "{}",
            named("Ports::cli()")
        );
    }
}

/// er-mcp's code outside tests, one file per entry.
fn mcp_sources() -> Vec<(PathBuf, String)> {
    rust_files(&crates().join("er-mcp/src"))
        .into_iter()
        .map(|file| {
            let code = code_of(&read(&file));
            (file, code)
        })
        .collect()
}

/// Each table cargo builds er-mcp's code with: `[dependencies]`,
/// `[build-dependencies]` and their `[target.<cfg>.…]` forms. The
/// dev-dependency tables are left out.
fn non_dev_dependency_tables(manifest: &toml::Table) -> Vec<&toml::Table> {
    let mut tables = dependency_tables_in(manifest);
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        for target in targets.values().filter_map(toml::Value::as_table) {
            tables.extend(dependency_tables_in(target));
        }
    }
    tables
}

fn dependency_tables_in(table: &toml::Table) -> Vec<&toml::Table> {
    ["dependencies", "build-dependencies", "build_dependencies"]
        .iter()
        .filter_map(|kind| table.get(*kind)?.as_table())
        .collect()
}

/// The package name of every workspace member.
#[expect(
    clippy::expect_used,
    reason = "a test helper: a manifest it cannot read fails the test"
)]
fn workspace_packages() -> Vec<String> {
    let root: toml::Table = read(&crates().join("../Cargo.toml"))
        .parse()
        .expect("the workspace manifest parses");
    let members = root
        .get("workspace")
        .and_then(|workspace| workspace.get("members"))
        .and_then(toml::Value::as_array)
        .expect("the workspace lists its members");
    members
        .iter()
        .filter_map(toml::Value::as_str)
        .map(|member| {
            let manifest: toml::Table = read(&crates().join("..").join(member).join("Cargo.toml"))
                .parse()
                .expect("a member manifest parses");
            manifest
                .get("package")
                .and_then(|package| package.get("name"))
                .and_then(toml::Value::as_str)
                .expect("a member names its package")
                .to_string()
        })
        .collect()
}

/// er-mcp's code reaches no workspace crate but er-service and er-protocol.
/// Every non-dev table counts, under the package's real name, so a
/// `package = "…"` rename does not hide one.
#[test]
fn er_mcp_depends_on_er_service_alone() {
    let manifest: toml::Table = read(&crates().join("er-mcp/Cargo.toml"))
        .parse()
        .expect("er-mcp's manifest parses");
    let workspace = workspace_packages();
    assert!(
        workspace.iter().any(|name| name == "er-engine"),
        "{workspace:?}"
    );
    let named: Vec<String> = non_dev_dependency_tables(&manifest)
        .into_iter()
        .flatten()
        .map(|(key, spec)| {
            spec.get("package")
                .and_then(toml::Value::as_str)
                .unwrap_or(key.as_str())
                .to_string()
        })
        .filter(|name| workspace.contains(name))
        .collect();
    assert!(
        named
            .iter()
            .all(|name| ["er-service", "er-protocol"].contains(&name.as_str())),
        "er-mcp's code depends on {named:?}"
    );
    assert!(named.iter().any(|name| name == "er-service"), "{named:?}");
}

/// MCP calls er-service's functions and starts no actor (ADR 0075).
#[test]
fn mcp_starts_no_actor() {
    for (file, code) in mcp_sources() {
        assert!(
            !code.contains("er_service::spawn"),
            "{} starts an actor (er_service::spawn)",
            file.display()
        );
        for name in [
            "WorkspaceDeps",
            "WorkspaceHandle",
            "ServiceHost",
            "AppOwner",
            "SidebarOwner",
        ] {
            assert_eq!(
                mentions(&code, name),
                0,
                "{} starts an actor ({name})",
                file.display()
            );
        }
    }
}

/// The projects record has one writer, the owner in er-service: MCP reads
/// and pins through it and writes no record itself.
#[test]
fn mcp_writes_no_projects_record_itself() {
    for (file, code) in mcp_sources() {
        for writer in [
            "projects_pins",
            "projects.json",
            "ProjectsFile>()",
            "fs::write",
            "fs::rename",
            "fs::copy",
            "File::create",
            "File::options",
            "OpenOptions",
        ] {
            assert!(
                !code.contains(writer),
                "{} writes the projects record itself ({writer})",
                file.display()
            );
        }
    }
}

/// The names of the `fn`s declared in the block that opens at `header`.
fn trait_methods(code: &str, header: &str) -> Vec<String> {
    let at = code.find(header).unwrap_or_else(|| panic!("no {header}"));
    let open = at + code.get(at..).and_then(|rest| rest.find('{')).unwrap_or(0);
    let block = code
        .get(open..source_scan::block_end(code, open))
        .unwrap_or_default();
    block
        .match_indices("fn ")
        .map(|(at, _)| {
            (block.get(at + 3..).unwrap_or_default().chars())
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect()
        })
        .collect()
}

/// Every method of the `GitHub` and `Git` ports. Each one is a direct port
/// call: er-mcp passes its `Ports` to a `headless` function and calls none
/// of them itself.
fn port_methods() -> Vec<String> {
    let github = code_of(&read(&crates().join("er-github/src/lib.rs")));
    let git = code_of(&read(&crates().join("er-git/src/cli.rs")));
    let mut names = trait_methods(&github, "pub trait GitHub:");
    names.extend(trait_methods(&git, "pub trait Git:"));
    names
}

/// A name that writes: the verbs the store and the annotation store use.
const WRITE_VERBS: [&str; 7] = [
    "write", "update", "delete", "remove", "restore", "archive", "create",
];

/// Every store writer: the `pub fn`s of er-store and of the engine's
/// annotation store whose name starts with a write verb.
fn store_writers() -> Vec<String> {
    let mut files = rust_files(&crates().join("er-store/src"));
    files.push(crates().join("er-engine/src/ai/annotation_store.rs"));
    let mut names: Vec<String> = files
        .iter()
        .flat_map(|file| functions(&code_of(&read(file))))
        .map(|(name, _)| name)
        .filter(|name| {
            WRITE_VERBS
                .iter()
                .any(|verb| name == verb || name.starts_with(&format!("{verb}_")))
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

const FILE_WRITES: [&str; 13] = [
    "fs::write",
    "remove_file",
    "remove_dir",
    "create_dir",
    "rename(",
    "File::create",
    "File::options",
    "OpenOptions",
    "fs::copy",
    "set_permissions",
    "hard_link",
    "::symlink(",
    "::soft_link(",
];

/// Whether `flat` calls `name` as a method (`.name(`), or also as a path
/// (`::name(`) when `paths` is set. A one-word name counts only with an
/// argument, so `RwLock::write()` is not a store write.
fn calls(flat: &str, name: &str, paths: bool) -> bool {
    let seps: &[&str] = if paths { &[".", "::"] } else { &["."] };
    seps.iter().any(|sep| {
        let needle = format!("{sep}{name}(");
        flat.match_indices(&needle).any(|(at, _)| {
            name.contains('_')
                || !(flat.get(at + needle.len()..)).is_some_and(|rest| rest.starts_with(')'))
        })
    })
}

/// Whether a `use` names `fs`, so no alias or grouped import hides a file write.
fn uses_fs(code: &str) -> bool {
    code.split(';').any(|piece| {
        let words: Vec<&str> = piece
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|word| !word.is_empty())
            .collect();
        words
            .iter()
            .rposition(|word| *word == "use")
            .is_some_and(|at| words[at..].contains(&"fs"))
    })
}

/// Whether a `use` renames a name a needle names (`use …::write_text as keep;`),
/// which would call the write under a name the needles do not hold. As in
/// er-tui's `tests/writes.rs`.
fn renames_a_write(code: &str, needles: &[&str]) -> Option<String> {
    let segments: Vec<&str> = needles
        .iter()
        .flat_map(|needle| needle.split(['.', ':']))
        .map(|segment| segment.trim_matches(|c: char| !c.is_alphanumeric() && c != '_'))
        .filter(|segment| !segment.is_empty())
        .collect();
    code.split(';').find_map(|piece| {
        let words: Vec<&str> = piece
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|word| !word.is_empty())
            .collect();
        let start = words.iter().rposition(|word| *word == "use")?;
        words[start..].windows(2).find_map(|pair| {
            let named = segments
                .iter()
                .any(|s| pair[0] == *s || (s.ends_with('_') && pair[0].starts_with(s)));
            (named && pair[1] == "as").then(|| pair[0].to_string())
        })
    })
}

/// `code` with each string literal, raw or not, emptied to `""`, so a URL
/// such as `….github.io` does not read as a field.
fn without_strings(code: &str) -> String {
    let mut out = String::new();
    let mut rest = code;
    while let Some(at) = rest.find('"') {
        let head = rest.get(..at).unwrap_or_default();
        let hashes = head.len() - head.trim_end_matches('#').len();
        let raw = head.get(..head.len() - hashes).unwrap_or_default();
        let is_raw = raw.ends_with('r')
            && !raw
                .get(..raw.len() - 1)
                .unwrap_or_default()
                .ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let tail = rest.get(at + 1..).unwrap_or_default();
        let end = if is_raw {
            let close = format!("\"{}", "#".repeat(hashes));
            tail.find(&close).map_or(tail.len(), |n| n + close.len())
        } else {
            let mut escaped = false;
            tail.char_indices()
                .find(|&(_, c)| {
                    let done = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    done
                })
                .map_or(tail.len(), |(n, _)| n + 1)
        };
        out.push_str(head);
        out.push_str("\"\"");
        rest = tail.get(end..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// Whether `code` reaches a port field: `.git` or `.github` as a whole
/// word, or a `Ports { … }` pattern. A port method can only be called on a
/// handle taken from one, under any receiver name, so this catches what a
/// method-name scan cannot (a `Vec`'s `push` reads like the git port's).
fn reaches_a_port(code: &str) -> Option<&'static str> {
    let code = without_strings(code);
    let flat: String = code.split_whitespace().collect();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let field = |name: &'static str| {
        let needle = format!(".{name}");
        flat.match_indices(&needle).any(|(at, _)| {
            !(flat.get(at + needle.len()..))
                .and_then(|rest| rest.chars().next())
                .is_some_and(word)
        })
    };
    ["git", "github"]
        .into_iter()
        .find(|name| field(name))
        .or_else(|| flat.contains("Ports{").then_some("Ports {"))
}

/// er-mcp's writes go through er-service's `headless` functions, whose
/// effects ADR 0075 lists: its own code takes no port handle and calls no
/// port method, store writer or file write, and renames none on import.
/// A call a macro builds from fragments (`$p.$v(…)`) is out of a text
/// scan's reach.
#[test]
fn mcp_writes_only_through_headless_functions() {
    let ports = port_methods();
    let store = store_writers();
    for known in ["submit_review", "pr_list_queue", "stage_file", "push"] {
        assert!(ports.iter().any(|name| name == known), "{known}: {ports:?}");
    }
    for known in ["write_text", "delete", "update_questions"] {
        assert!(store.iter().any(|name| name == known), "{known}: {store:?}");
    }
    let sources = mcp_sources();
    assert!(sources.iter().any(|(file, _)| file.ends_with("server.rs")));
    let mut all: Vec<&str> = FILE_WRITES.to_vec();
    all.extend(ports.iter().chain(&store).map(String::as_str));
    for (file, code) in &sources {
        let named = |what: &str| format!("{} names {what}", file.display());
        let flat: String = code.split_whitespace().collect();
        let renamed = renames_a_write(code, &all);
        assert!(renamed.is_none(), "{} renames {renamed:?}", file.display());
        let port = reaches_a_port(code);
        assert!(
            port.is_none(),
            "{} reaches the port {port:?}",
            file.display()
        );
        for name in ports.iter().filter(|name| *name != "push") {
            assert!(!calls(&flat, name, false), "{}", named(name));
        }
        for name in &store {
            let word = name.contains('_') && mentions(code, name) > 0;
            assert!(!word && !calls(&flat, name, true), "{}", named(name));
        }
        for needle in FILE_WRITES {
            assert!(!flat.contains(needle), "{}", named(needle));
        }
        assert!(!uses_fs(code), "{}", named("fs"));
    }
}

#[test]
fn an_import_rename_of_a_write_is_found() {
    let all = ["write_text", "fs::write", "pr_list_queue"];
    for code in [
        "use er_store::write_text as keep;",
        "use std::{io, fs::write as keep};",
        "use er_service::headless::{x, pr_list_queue as list};",
    ] {
        assert!(renames_a_write(code, &all).is_some(), "{code}");
    }
    for code in [
        "use er_store::write_text;",
        "use std::fmt::Write as _;",
        "use er_service::other as keep; fn write_text() {}",
    ] {
        assert!(renames_a_write(code, &all).is_none(), "{code}");
    }
}

#[test]
fn a_port_field_is_found_outside_strings_only() {
    for code in [
        "let g = ports.git.clone(); let _ = g.push(\"/\");",
        "run(&*self.ports.github, x)",
        "let Ports { git, .. } = ports;",
    ] {
        assert!(reaches_a_port(code).is_some(), "{code}");
    }
    for code in [
        "let url = \"https://x.github.io/a.git\";",
        "let url = r#\"see \"x\".github.io\"#;",
        "let s = \"a\\\"b.git\"; list.push(s);",
        "let gitlab = self.github_token;",
    ] {
        assert!(reaches_a_port(code).is_none(), "{code}");
    }
}

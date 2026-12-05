//! ADR 0098

use std::path::PathBuf;

use anyhow::bail;
use er_lint_gate::engine_drain::{self, LIST_FILE, SOURCE};
use er_lint_gate::engine_imports::{self, BUDGET_FILE};

fn main() {
    let prune = std::env::args().skip(1).any(|a| a == "--prune");
    match run(prune) {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(err) => {
            eprintln!("er-engine-drain: {err:#}");
            std::process::exit(2);
        }
    }
}

fn workspace_root() -> anyhow::Result<PathBuf> {
    let mut dir = std::env::current_dir()?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() && std::fs::read_to_string(&manifest)?.contains("[workspace]") {
            return Ok(dir);
        }
        if !dir.pop() {
            bail!("no workspace Cargo.toml above the current directory");
        }
    }
}

fn run(prune: bool) -> anyhow::Result<bool> {
    let root = workspace_root()?;
    let files_ok = run_files(&root, prune)?;
    let imports_ok = run_imports(&root, prune)?;
    Ok(files_ok && imports_ok)
}

fn run_files(root: &std::path::Path, prune: bool) -> anyhow::Result<bool> {
    let drain = if prune {
        engine_drain::prune(root)?
    } else {
        engine_drain::check(root)?
    };
    if prune {
        println!(
            "er-engine-drain: pruned {LIST_FILE} to {} files ({} removed)",
            drain.pruned.len(),
            drain.stale.len()
        );
    }
    for file in &drain.unlisted {
        println!("  {file}: new file in {SOURCE}");
    }
    if !prune {
        for file in &drain.stale {
            println!("  {file}: listed in {LIST_FILE} but gone");
        }
    }
    let failures = failures(&drain, prune);
    if !failures.is_empty() {
        println!();
        for line in failures {
            println!("{line}");
        }
        return Ok(false);
    }
    if !prune {
        println!("er-engine-drain: ok ({} engine files)", drain.pruned.len());
    }
    Ok(true)
}

fn run_imports(root: &std::path::Path, prune: bool) -> anyhow::Result<bool> {
    let imports = if prune {
        engine_imports::prune(root)?
    } else {
        engine_imports::check(root)?
    };
    let total: usize = imports.pruned.values().sum();
    if prune {
        println!(
            "er-engine-drain: pruned {BUDGET_FILE} to {} files, {total} references",
            imports.pruned.len()
        );
    }
    let lines = import_lines(&imports, prune);
    if !lines.is_empty() {
        println!();
        for line in lines {
            println!("{line}");
        }
        return Ok(false);
    }
    if !prune {
        println!(
            "er-engine-drain: ok ({total} er_engine references in {} er-service files)",
            imports.pruned.len()
        );
    }
    Ok(true)
}

fn import_lines(imports: &engine_imports::Imports, prune: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for (file, allowed, now) in &imports.over {
        lines.push(format!(
            "  {file}: {now} er_engine references, budget {allowed}"
        ));
    }
    for (file, now) in &imports.unbudgeted {
        lines.push(format!(
            "  {file}: {now} er_engine references, not in {BUDGET_FILE}"
        ));
    }
    if !prune {
        for (file, allowed, now) in &imports.stale {
            lines.push(format!(
                "  {file}: {now} er_engine references, budget {allowed}"
            ));
        }
    }
    if !imports.over.is_empty() || !imports.unbudgeted.is_empty() {
        lines.push(
            "er-engine-drain: FAILED — er-service's production code may not reference er_engine more (ADR 0098).".into(),
        );
        lines.push("Put the code where ADR 0098's destination rule sends it.".into());
    }
    if !prune && !imports.stale.is_empty() {
        lines.push(format!(
            "er-engine-drain: FAILED — er_engine references fell; run `just engine-drain-prune` to shrink {BUDGET_FILE}."
        ));
    }
    lines
}

fn failures(drain: &engine_drain::Drain, prune: bool) -> Vec<&'static str> {
    let mut lines = Vec::new();
    if !drain.unlisted.is_empty() {
        lines.push(
            "er-engine-drain: FAILED — er-engine is drained and gains no new file (ADR 0098).",
        );
        lines.push("Put the code where ADR 0098's destination rule sends it.");
    }
    if !prune && !drain.stale.is_empty() {
        lines.push(
            "er-engine-drain: FAILED — engine files were removed; run `just engine-drain-prune`.",
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(unlisted: &[&str], stale: &[&str]) -> engine_drain::Drain {
        engine_drain::Drain {
            unlisted: unlisted.iter().map(|s| s.to_string()).collect(),
            stale: stale.iter().map(|s| s.to_string()).collect(),
            pruned: Default::default(),
        }
    }

    #[test]
    fn names_both_failures_when_new_and_stale_files_coexist() {
        let lines = failures(&drain(&["new.rs"], &["gone.rs"]), false).join("\n");
        assert!(lines.contains("gains no new file"));
        assert!(lines.contains("engine-drain-prune"));
    }

    #[test]
    fn names_only_the_stale_failure_alone() {
        let lines = failures(&drain(&[], &["gone.rs"]), false).join("\n");
        assert!(!lines.contains("gains no new file"));
        assert!(lines.contains("engine-drain-prune"));
    }

    #[test]
    fn prune_never_reports_stale() {
        assert!(failures(&drain(&[], &["gone.rs"]), true).is_empty());
    }
}

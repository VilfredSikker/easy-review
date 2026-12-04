//! ADR 0098

use std::path::PathBuf;

use anyhow::bail;
use er_lint_gate::engine_drain::{self, LIST_FILE, SOURCE};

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
    let drain = if prune {
        engine_drain::prune(&root)?
    } else {
        engine_drain::check(&root)?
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
    if !drain.unlisted.is_empty() {
        println!();
        println!(
            "er-engine-drain: FAILED — er-engine is drained and gains no new file (ADR 0098)."
        );
        println!("Put the code where ADR 0098's destination rule sends it.");
        return Ok(false);
    }
    if !prune && !drain.stale.is_empty() {
        println!();
        println!(
            "er-engine-drain: FAILED — engine files were removed; run `just engine-drain-prune`."
        );
        return Ok(false);
    }
    if !prune {
        println!("er-engine-drain: ok ({} engine files)", drain.pruned.len());
    }
    Ok(true)
}

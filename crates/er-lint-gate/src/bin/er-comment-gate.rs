//! ADR 0076

use std::path::PathBuf;

use anyhow::{bail, Context};
use er_lint_gate::comments::{self, BUDGET_FILE};
use er_lint_gate::ratchet::{ratchet, Baseline};

struct Flags {
    prune: bool,
    accept: bool,
    report: bool,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = Flags {
        prune: args.iter().any(|a| a == "--prune"),
        accept: args.iter().any(|a| a == "--accept"),
        report: args.iter().any(|a| a == "--report"),
    };
    match run(&flags) {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(err) => {
            eprintln!("er-comment-gate: {err:#}");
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

fn write_budget(path: &std::path::Path, budget: &Baseline) -> anyhow::Result<()> {
    let mut json = serde_json::to_string_pretty(budget)?;
    json.push('\n');
    std::fs::write(path, json).with_context(|| format!("writing {}", path.display()))
}

fn run(flags: &Flags) -> anyhow::Result<bool> {
    let root = workspace_root()?;
    let budget_path = root.join(BUDGET_FILE);
    let budget: Baseline = match std::fs::read_to_string(&budget_path) {
        Ok(text) => {
            serde_json::from_str(&text).with_context(|| format!("parsing {BUDGET_FILE}"))?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Baseline::new(),
        Err(err) => return Err(err).context(BUDGET_FILE),
    };
    let (current, lines) = comments::count(&root)?;
    let total =
        |b: &Baseline| -> usize { b.values().flat_map(|m| m.values()).map(|c| c.count).sum() };

    if flags.report {
        let mut rows: Vec<(usize, &str)> =
            lines.iter().map(|(f, l)| (l.len(), f.as_str())).collect();
        rows.sort_unstable_by(|a, b| b.cmp(a));
        for (n, file) in rows {
            println!("{n:6}  {file}");
        }
        println!(
            "{:6}  total comment lines in {} files",
            total(&current),
            lines.len()
        );
        return Ok(true);
    }

    if flags.accept {
        write_budget(&budget_path, &current)?;
        println!(
            "er-comment-gate: wrote {BUDGET_FILE} ({} comment lines)",
            total(&current)
        );
        return Ok(true);
    }

    let result = ratchet(&current, &budget);
    if flags.prune {
        write_budget(&budget_path, &result.pruned)?;
        println!(
            "er-comment-gate: pruned {BUDGET_FILE} to {} comment lines (was {})",
            total(&result.pruned),
            total(&budget)
        );
        return Ok(result.over.is_empty());
    }

    for entry in &result.over {
        let at: Vec<String> = lines
            .iter()
            .find(|(f, _)| *f == entry.file)
            .map(|(_, l)| l.iter().take(20).map(ToString::to_string).collect())
            .unwrap_or_default();
        println!(
            "  {}: {} comment lines, budget {} — comment lines at {}",
            entry.file,
            entry.count,
            entry.allowed,
            at.join(", ")
        );
    }
    for entry in &result.stale {
        println!(
            "  {}: {} comment lines, budget {} — budget is stale",
            entry.file, entry.count, entry.allowed
        );
    }
    if !result.over.is_empty() {
        println!();
        println!("er-comment-gate: FAILED — code carries no comments (ADR 0076).");
        println!("Delete the comment. If it records a decision, move it into an ADR and");
        println!("leave a bare `// ADR NNNN` pointer. A renamed file: `just comment-gate-accept`.");
        return Ok(false);
    }
    if !result.stale.is_empty() {
        println!();
        println!("er-comment-gate: FAILED — comments were removed; run `just comment-gate-prune`.");
        return Ok(false);
    }
    println!(
        "er-comment-gate: ok ({} budgeted comment lines)",
        total(&budget)
    );
    Ok(true)
}

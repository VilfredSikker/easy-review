// SCIP comparison for ER-133 part A (throwaway spike).
//
// Reads a SCIP ground-truth index, runs the tree-sitter extraction (the spike's
// caller detection), then measures caller-file precision/recall over a sample of
// callable definitions drawn from files changed by the sampling window.
//
// Usage:
//   compare --scip <index.scip> --repo <root> --changed <list.txt> --lang rust|ts
//
// <list.txt> is one file path per line, normalized to the same root as the SCIP
// documents (repo-root-relative for rust, desktop-ui-relative for ts).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use code_graph_spike::extract::extract;
use protobuf::Message;
use scip::types::{Index, SymbolRole};

const DEF_BIT: i32 = SymbolRole::Definition as i32; // 1

#[derive(Debug, Clone)]
struct ScipDef {
    file: String,
    line: i32, // 0-based start line of the name identifier
    symbol: String,
}

fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn is_module_root(path: &str) -> bool {
    let base = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    matches!(base, "mod.rs" | "lib.rs" | "index.ts")
}

fn is_local_symbol(sym: &str) -> bool {
    sym.starts_with("local ")
}

fn is_callable_kind(kind: &str, lang_is_rust: bool) -> bool {
    if lang_is_rust {
        kind == "function_item"
    } else {
        matches!(
            kind,
            "function_declaration" | "generator_function_declaration" | "method_definition"
        )
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut scip_path: Option<String> = None;
    let mut repo: Option<String> = None;
    let mut changed_path: Option<String> = None;
    let mut lang: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--scip" => {
                scip_path = Some(args[i + 1].clone());
                i += 1;
            }
            "--repo" => {
                repo = Some(args[i + 1].clone());
                i += 1;
            }
            "--changed" => {
                changed_path = Some(args[i + 1].clone());
                i += 1;
            }
            "--lang" => {
                lang = Some(args[i + 1].clone());
                i += 1;
            }
            other => panic!("unknown arg {other}"),
        }
        i += 1;
    }

    let scip_path = scip_path.expect("--scip");
    let repo = repo.expect("--repo");
    let changed_path = changed_path.expect("--changed");
    let lang = lang.expect("--lang");
    let lang_is_rust = lang == "rust";

    // 1. Changed files (sampling window).
    let changed_txt = fs::read_to_string(&changed_path).expect("read changed list");
    let changed: HashSet<String> = changed_txt
        .lines()
        .map(|l| l.trim().trim_start_matches("./").to_string())
        .filter(|l| !l.is_empty())
        .collect();

    // 2. Spike extraction (the returned-caller side).
    let ex = extract(Path::new(&repo));

    // spike defs by (file, line) -> (name, kind), and name -> defs / ref files.
    let mut spike_defs_by_file: HashMap<String, Vec<(usize, String, String)>> = HashMap::new();
    let mut name_to_defs: HashMap<String, Vec<(String, usize)>> = HashMap::new();
    for d in &ex.defs {
        spike_defs_by_file
            .entry(d.file.clone())
            .or_default()
            .push((d.line, d.name.clone(), d.kind.clone()));
        name_to_defs
            .entry(d.name.clone())
            .or_default()
            .push((d.file.clone(), d.line));
    }
    let mut name_to_ref_files: HashMap<String, HashSet<String>> = HashMap::new();
    for r in &ex.refs {
        name_to_ref_files
            .entry(r.name.clone())
            .or_default()
            .insert(r.file.clone());
    }

    // 3. SCIP ground truth (global symbols only; locals are reused, not unique).
    let bytes = fs::read(&scip_path).expect("read scip");
    let index = Index::parse_from_bytes(&bytes).expect("parse scip");

    let mut scip_defs: Vec<ScipDef> = Vec::new();
    let mut symbol_to_ref_files: HashMap<String, HashSet<String>> = HashMap::new();

    for doc in &index.documents {
        // .svelte is out of both sides (scip-typescript emits Svelte documents,
        // and the tree-sitter spike does not parse them).
        if doc.language == "Svelte" || doc.relative_path.ends_with(".svelte") {
            continue;
        }
        let doc_path = doc.relative_path.trim_start_matches("./").to_string();
        for occ in &doc.occurrences {
            if occ.symbol.is_empty() || is_local_symbol(&occ.symbol) {
                continue;
            }
            if occ.symbol_roles & DEF_BIT != 0 {
                if occ.range.len() >= 3 {
                    scip_defs.push(ScipDef {
                        file: doc_path.clone(),
                        line: occ.range[0],
                        symbol: occ.symbol.clone(),
                    });
                }
            } else {
                symbol_to_ref_files
                    .entry(occ.symbol.clone())
                    .or_default()
                    .insert(doc_path.clone());
            }
        }
    }

    eprintln!(
        "scip: {} docs, {} global def occurrences; spike: {} files, {} defs, {} refs",
        index.documents.len(),
        scip_defs.len(),
        ex.files,
        ex.defs.len(),
        ex.refs.len()
    );

    // 4. Candidate definitions: SCIP global defs in changed files, with >=1
    // external ref, that match a spike-extracted callable def (same file, line
    // within tolerance).
    struct Cand<'a> {
        d: &'a ScipDef,
        name: String,
    }

    let mut candidates: Vec<Cand> = Vec::new();
    for d in &scip_defs {
        if !changed.contains(&d.file) {
            continue;
        }
        let external = symbol_to_ref_files
            .get(&d.symbol)
            .map(|s| s.iter().any(|f| f != &d.file))
            .unwrap_or(false);
        if !external {
            continue;
        }
        // Match a spike callable def at this exact file+line. The SCIP range
        // points at the name identifier (0-based); the spike records the def
        // node's 1-based start line, and a function's name sits on its first
        // line, so spike_line == scip_line + 1.
        let scip_l = d.line as i64 + 1;
        let name_opt = spike_defs_by_file.get(&d.file).and_then(|list| {
            list.iter()
                .find(|(line, _, kind)| is_callable_kind(kind, lang_is_rust) && *line as i64 == scip_l)
                .map(|(_, name, _)| name.clone())
        });
        if let Some(name) = name_opt {
            candidates.push(Cand { d, name });
        }
    }

    // 5. Sort by FNV-1a hash of "file:line" (deterministic pseudo-random order).
    let mut sorted = candidates;
    sorted.sort_by_key(|c| fnv1a(&format!("{}:{}", c.d.file, c.d.line)));
    sorted.dedup_by(|a, b| a.d.file == b.d.file && a.d.line == b.d.line && a.d.symbol == b.d.symbol);

    // 6. Select 30 for this language, forcing >=12 module-root first (in hash
    // order) so the module-root quota fills deterministically.
    let mut selected: Vec<&Cand> = Vec::new();
    let mut module_roots = 0usize;
    for c in &sorted {
        if module_roots >= 12 {
            break;
        }
        if !is_module_root(&c.d.file) {
            continue;
        }
        selected.push(c);
        module_roots += 1;
    }
    for c in &sorted {
        if selected.len() >= 30 {
            break;
        }
        if selected.iter().any(|s| s.d.file == c.d.file && s.d.line == c.d.line) {
            continue;
        }
        selected.push(c);
    }

    let sample = selected;
    let module_root_selected = sample.iter().filter(|c| is_module_root(&c.d.file)).count();

    // 7. Metrics.
    struct Row {
        file: String,
        line: i32,
        name: String,
        tp: usize,
        fp: usize,
        fn_: usize,
        returned: usize,
        truth: usize,
        module_root: bool,
        ambiguous: bool,
    }

    let mut rows: Vec<Row> = Vec::new();

    for c in &sample {
        let d = c.d;
        let truth_set: HashSet<String> = symbol_to_ref_files
            .get(&d.symbol)
            .map(|s| s.iter().filter(|f| *f != &d.file).cloned().collect())
            .unwrap_or_default();
        let truth = truth_set.len();

        let defs = name_to_defs.get(&c.name).cloned().unwrap_or_default();
        let multi = defs.len() > 1;
        let single_in_our_file = defs.len() == 1 && defs[0].0 == d.file;
        let returned_set: HashSet<String> = if single_in_our_file {
            name_to_ref_files
                .get(&c.name)
                .map(|s| s.iter().filter(|f| *f != &d.file).cloned().collect())
                .unwrap_or_default()
        } else {
            HashSet::new()
        };

        let returned = returned_set.len();
        let tp = returned_set.intersection(&truth_set).count();
        let fp = returned - tp;
        let fn_ = truth - tp;

        rows.push(Row {
            file: d.file.clone(),
            line: d.line,
            name: c.name.clone(),
            tp,
            fp,
            fn_,
            returned,
            truth,
            module_root: is_module_root(&d.file),
            ambiguous: multi,
        });
    }

    let sum_tp: usize = rows.iter().map(|r| r.tp).sum();
    let sum_returned: usize = rows.iter().map(|r| r.returned).sum();
    let sum_truth: usize = rows.iter().map(|r| r.truth).sum();
    let precision = if sum_returned == 0 { 0.0 } else { sum_tp as f64 / sum_returned as f64 };
    let recall = if sum_truth == 0 { 0.0 } else { sum_tp as f64 / sum_truth as f64 };

    let root_rows: Vec<&Row> = rows.iter().filter(|r| r.module_root).collect();
    let root_tp: usize = root_rows.iter().map(|r| r.tp).sum();
    let root_returned: usize = root_rows.iter().map(|r| r.returned).sum();
    let root_precision = if root_returned == 0 { 0.0 } else { root_tp as f64 / root_returned as f64 };

    let mean_prec: Vec<f64> = rows
        .iter()
        .filter(|r| r.returned > 0)
        .map(|r| r.tp as f64 / r.returned as f64)
        .collect();
    let mean_prec = if mean_prec.is_empty() { 0.0 } else { mean_prec.iter().sum::<f64>() / mean_prec.len() as f64 };
    let mean_rec: Vec<f64> = rows
        .iter()
        .filter(|r| r.truth > 0)
        .map(|r| r.tp as f64 / r.truth as f64)
        .collect();
    let mean_rec = if mean_rec.is_empty() { 0.0 } else { mean_rec.iter().sum::<f64>() / mean_rec.len() as f64 };

    let ambiguous_count = rows.iter().filter(|r| r.ambiguous).count();

    println!("== part A comparison ({lang}) ==");
    println!("sample size: {}", sample.len());
    println!("module-root selected: {module_root_selected}");
    println!("ambiguous (multi-def name) sampled defs: {ambiguous_count}");
    println!("pooled caller-file precision: {precision:.4}");
    println!("pooled caller-file recall:    {recall:.4}");
    println!("module-root pooled precision: {root_precision:.4}");
    println!("per-symbol mean precision:    {mean_prec:.4}");
    println!("per-symbol mean recall:       {mean_rec:.4}");
    println!();
    println!("sum TP={sum_tp} returned={sum_returned} truth={sum_truth}");
    println!();
    for r in &rows {
        println!(
            "{}:{} {}  truth={} returned={} tp={} fp={} fn={} root={} amb={}",
            r.file, r.line, r.name, r.truth, r.returned, r.tp, r.fp, r.fn_,
            r.module_root, r.ambiguous
        );
    }
}

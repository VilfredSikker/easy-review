use std::collections::BTreeMap;
use std::path::Path;
use code_graph_spike::extract::extract;

fn main() {
    let root = std::env::args()
        .nth(1)
        .expect("usage: code-graph-spike <repo-root>");
    let root_path = Path::new(&root);

    let ex = extract(root_path);

    let mut by_name: BTreeMap<&str, Vec<&code_graph_spike::extract::Def>> = BTreeMap::new();
    for d in &ex.defs {
        by_name.entry(d.name.as_str()).or_default().push(d);
    }

    println!("files indexed: {}", ex.files);
    println!("defs: {}  refs: {}", ex.defs.len(), ex.refs.len());
    println!();

    let mut emitted = 0usize;
    for (name, ds) in &by_name {
        if ds.len() != 1 {
            continue;
        }
        let d = ds[0];
        let mut callers: Vec<&code_graph_spike::extract::Ref> = ex
            .refs
            .iter()
            .filter(|r| r.name == *name && r.file != d.file)
            .collect();
        if callers.is_empty() {
            continue;
        }
        emitted += 1;
        println!("{} ({}, {}:{})", name, d.kind, d.file, d.line);
        callers.sort_by_key(|r| (&r.file, r.line));
        for c in callers {
            println!("    {}:{}", c.file, c.line);
        }
    }
    println!();
    println!("{} uniquely-named defs with out-of-file callers", emitted);
}

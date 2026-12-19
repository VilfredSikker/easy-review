use std::fs;
use protobuf::Message;
use scip::types::{Index, SymbolRole};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let scip_path = &args[1];
    let filter = args.get(2).map(|s| s.as_str()).unwrap_or("");

    let bytes = fs::read(scip_path).expect("read");
    let index = Index::parse_from_bytes(&bytes).expect("parse");

    let meta = &index.metadata;
    let proj = meta.project_root.clone();
    eprintln!("project_root: {proj}");
    if let Some(ti) = meta.tool_info.as_ref() {
        eprintln!("tool: {} {}", ti.name, ti.version);
    }

    for doc in &index.documents {
        if !filter.is_empty() && !doc.relative_path.contains(filter) {
            continue;
        }
        println!("== {} (lang={}) occurrences={}", doc.relative_path, doc.language, doc.occurrences.len());
        for occ in &doc.occurrences {
            if occ.symbol.is_empty() {
                continue;
            }
            let roles = occ.symbol_roles;
            let def = roles & (SymbolRole::Definition as i32) != 0;
            let rw = if roles & (SymbolRole::ReadAccess as i32) != 0 { "r" } else { "" };
            let ww = if roles & (SymbolRole::WriteAccess as i32) != 0 { "w" } else { "" };
            let iw = if roles & (SymbolRole::Import as i32) != 0 { "i" } else { "" };
            let range = occ.range.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",");
            let sym = &occ.symbol;
            let short = if sym.len() > 80 { &sym[..80] } else { sym.as_str() };
            println!(
                "  range=[{range}] role={roles} ({}{}{}{}) sym={short}",
                if def { "D" } else { "-" }, rw, ww, iw
            );
        }
    }
}

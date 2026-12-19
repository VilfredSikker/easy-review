use std::path::Path;
use code_graph_spike::extract::extract;

fn main() {
    let root = std::env::args().nth(1).expect("root");
    let name = std::env::args().nth(2).expect("name");
    let ex = extract(Path::new(&root));
    println!("defs named {name}:");
    for d in &ex.defs {
        if d.name == name {
            println!("  {}:{} ({})", d.file, d.line, d.kind);
        }
    }
    println!("refs named {name}:");
    for r in &ex.refs {
        if r.name == name {
            println!("  {}:{}", r.file, r.line);
        }
    }
}

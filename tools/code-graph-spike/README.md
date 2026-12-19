# code-graph-spike

Throwaway spike for ER-133 (caller facts / code index). Never merged as product
code; the ADR and measurement record travel on `agents/osr-er133`, this crate
lives on `agents/osr-er133-spike`.

What it does today: walks a repo, parses `.rs` / `.ts` / `.tsx` with tree-sitter,
extracts definitions (name, kind, file, line) and call references, then prints,
for every name with a single definition, the caller files outside that file.
Resolution is name-based and single-def only.

Binaries:

- `code-graph-spike <repo-root>` — the extractor (defs + call refs).
- `compare --scip <index.scip> --repo <root> --changed <list.txt> --lang rust|ts`
  — reads a SCIP ground-truth index and measures caller-file precision/recall
  over the ADR 0133 sample. Results and method notes are in `results/`.
- `dump <index.scip> [file-substring]` — prints raw SCIP occurrences.
- `nameprobe <root> <name>` — prints one name's defs/refs from the extraction.

Build and run:

```sh
cargo run --release -- <repo-root>
```

Dependencies are pinned exactly (tree-sitter 0.24.7, tree-sitter-rust 0.23.3,
tree-sitter-typescript 0.23.2) because the ADR commits to cc-only grammars and a
pinned workspace table before any measurement.

## SCIP ground truth (part A)

Compiler-backed indexes are made once, at the spike's base commit
(origin/goal/open-source-reviewer):

```sh
# Rust: rust-analyzer's SCIP indexer over the repo
rustup component add rust-analyzer
rust-analyzer scip --output er-rust.scip <repo-root>

# TypeScript: scip-typescript over desktop-ui (needs its node_modules installed first)
bun install --cwd desktop-ui
npx @sourcegraph/scip-typescript index --output er-ts.scip desktop-ui
```

The comparison (`compare`, with `dump` and `nameprobe` for debugging) is the
part-A slice; `results/` holds the 2026-12-19 run and its method notes.

## Known gaps (not product code)

- No import-based resolution: a reference to a name is a caller only when the
  name has one definition in the repo. Multi-def names are dropped, not counted
  as ambiguous yet.
- Only `call_expression` nodes become references; calls inside macro
  invocations (`assert_eq!`, `format!`, …) sit in token trees and are missed.
- `.svelte` is not parsed (scip-typescript does not read it either); `.js` /
  `.jsx` are not indexed in this slice.
- defs/refs are a first pass over a handful of node kinds, not a full tags
  query.

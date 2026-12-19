# code-graph-spike

Throwaway spike for ER-133 (caller facts / code index). Never merged as product
code; the ADR and measurement record travel on `agents/osr-er133`, this crate
lives on `agents/osr-er133-spike`.

What it does today: walks a repo, parses `.rs` / `.ts` / `.tsx` with tree-sitter,
extracts definitions (name, kind, file, line) and call references, then prints,
for every name with a single definition, the caller files outside that file.
Resolution is name-based and single-def only — the import-based resolution and
the SCIP comparison are the next slices.

Build and run:

```sh
cargo run --release -- <repo-root>
```

Dependencies are pinned exactly (tree-sitter 0.24.7, tree-sitter-rust 0.23.3,
tree-sitter-typescript 0.23.2) because the ADR commits to cc-only grammars and a
pinned workspace table before any measurement.

## Known gaps (not product code)

- No import-based resolution: a reference to a name is a caller only when the
  name has one definition in the repo. Multi-def names are dropped, not counted
  as ambiguous yet.
- `.svelte` is not parsed (scip-typescript does not read it either); `.js` /
  `.jsx` are not indexed in this slice.
- defs/refs are a first pass over a handful of node kinds, not a full tags
  query.

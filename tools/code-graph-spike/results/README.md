# Part A results (ER-133)

Run date 2026-12-19. Ground truth: rust-analyzer 1.98.0 SCIP (Rust, over the
spike base `7c281bdd0`) and scip-typescript 0.6.2 (TypeScript, over `desktop-ui`
at the same base). Sampling window: the last 40 first-parent merges into
`origin/staging`, listed in `sampling-window.txt`.

## How to reproduce

```sh
# ground truth
rust-analyzer scip --output /tmp/er-rust.scip <repo-root>
bun install --cwd desktop-ui
npx -y @sourcegraph/scip-typescript index --output /tmp/er-ts.scip desktop-ui

# sampling window -> changed files
git log --first-parent --merges --format='%H' -n 40 origin/staging > /tmp/merges.txt
while read m; do git diff --name-only "$m^1" "$m"; done < /tmp/merges.txt | sort -u > /tmp/changed.txt
grep -E '^desktop-ui/.*\.(ts|tsx)$' /tmp/changed.txt | sed 's#^desktop-ui/##' | sort -u > /tmp/changed-ts.txt

# compare (from tools/code-graph-spike)
cargo run --release --bin compare -- --scip /tmp/er-rust.scip --repo <repo-root> --changed /tmp/changed.txt --lang rust
cargo run --release --bin compare -- --scip /tmp/er-ts.scip --repo desktop-ui --changed /tmp/changed-ts.txt --lang ts
```

`compare` draws the 60-symbol sample (30 Rust + 30 TypeScript, >=12 module-root)
by the pre-registered rule in ADR 0133 and prints pooled caller-file precision
and recall. `dump` prints raw SCIP occurrences and `nameprobe` prints one
name's defs/refs from the tree-sitter extraction; both were used to debug the
measurement.

## Headline numbers

| language | precision | recall | module-root precision | sample | ambiguous |
| --- | --- | --- | --- | --- | --- |
| Rust | 1.00 (84/84) | 0.59 (84/143) | 1.00 (12 defs) | 30 | 9/30 |
| TypeScript | 0.52 (29/56) | 0.60 (29/48) | n/a (no `index.ts`) | 30 | 10/30 |

Verdict: part A fails (no-go). See ADR 0133 for the full record.

## Method notes

- Only callable definitions are sampled: Rust `function_item`; TypeScript
  `function_declaration` / `generator_function_declaration` / `method_definition`.
- `local N` SCIP symbols are excluded: both indexers reuse the index across
  scopes, so they are not unique.
- `.svelte` and Svelte-language documents are out of both sides (as committed).
- "Reference" = any SCIP occurrence of the symbol outside its defining file;
  rust-analyzer and scip-typescript emit role 0 for every reference, so a call
  and an import are not separable in the ground truth.
- The spike returns a caller file only when the name has a single definition in
  the repo (single-def name matching, no import resolution).

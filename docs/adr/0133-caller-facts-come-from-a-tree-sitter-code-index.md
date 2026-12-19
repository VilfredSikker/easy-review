# Caller facts come from a tree-sitter code index, gated by a measured go/no-go

_Area: findings._

_In force._

A change's reach (ADR 0039) today is judged by triage from the change facts the
engine computes. Caller facts — which existing code outside the diff calls into
the changed code — would sharpen that judgement, but only if they are accurate
enough to trust and change enough review outcomes to matter. This ADR fixes the
parser, the languages, the resolution, and the storage for caller facts, commits
the accuracy and effect targets before any measurement, and records the
go/no-go the spike measured.

## Parser, languages, resolution, storage

- **Parser: tree-sitter**, grammar crates plus each grammar's tags query for
  definitions and references, confined to the code-graph crate. An LSP was
  rejected because it needs a language server installed per language at run time
  and is slow to start. ctags plus ripgrep was rejected because ctags is an
  external binary and ripgrep references are text matches — the failure ADR 0036
  already measured.
- **Resolution:** a reference to name N in file F is a caller of the definition
  of N in file D when D holds the only definition of N in the repo, or F imports
  D (a Rust use path, a TS/JS relative import, or a tsconfig path). Otherwise the
  reference is ambiguous and is reported by count only.
- **Languages:** Rust and TypeScript/JavaScript first, because this repo can
  measure them; Python and Go next; Java is out of the epic.
- **Storage:** one repo-scoped enveloped code-index kind under `repos/<repo>/`,
  like risk-rules (ADR 0063, ADR 0064), keyed by git blob hash. A version bump
  rebuilds it. SQLite only if the spike shows the JSON is too big — above 20 MB
  or a load above 300 ms on this repo. Blob keys come from committed files via
  git ls-tree, and dirty files are hashed in-process the way git does it
  (sha1 of `blob <len>\0` plus the bytes).

## Targets, committed before the first measurement run

### Part A — accuracy against SCIP ground truth

- Caller-file precision >= 0.85 and recall >= 0.75 per language (Rust, and
  TypeScript), and precision >= 0.75 on the module-root stratum (`mod.rs`,
  `lib.rs`, `index.ts`).
- Each number is pooled over caller files: the sum of correct caller files over
  the sum returned (precision) and over the sum true (recall). Per-symbol means
  are reported and do not gate.
- At least 30 symbols per language. The sampling window (the last 40 first-parent
  merges into staging) is widened 20 merges at a time until each quota fills.
- An ambiguous reference is not a returned caller (it cannot hurt precision) and
  is a missed one (it hurts recall). The ambiguous share is reported.
- TypeScript truth and results cover `.ts` and `.tsx` only. Callers in `.svelte`
  files are out of both sides, and the gap is named.

### Part B — effect on review outcomes

- 20 pull requests: the most recent merged staging PRs whose diff edits an
  existing non-test function that has a SCIP caller outside the diff.
- For each PR the spike author writes one planted break that breaks that
  out-of-diff caller (a new None/Err/empty return the caller unwraps, swapped
  arguments, changed units), recorded in a fixture with the breaking caller's
  path:line before any run.
- The default review flow runs on the same model, twice per arm: arm A is
  today's change-facts, arm B adds a callers section from the prototype. That is
  80 runs, 40 per arm, paired by PR.
- Detection is a finding that names the breaking caller or the broken contract,
  graded against the fixture's path:line or contract with the arm label hidden.
- Go needs: arm B detection minus arm A detection >= 25 points; each of the two
  arm-B passes over the 20 PRs detects more breaks than each of the two arm-A
  passes; median input tokens up no more than 15%; at most 2 findings across the
  40 arm-B runs cite a wrong caller; and arm B is worse than arm A on at most 2
  of the 20 PRs.
- If arm A already detects 70% or more of the breaks, that is a no-go for the
  proactive caller-scan task: grep already finds them, and the ceiling is not
  argued.
- A crashed run is rerun once in its slot. There are no other reruns and no
  threshold edits after the first run.

## Measurement method

- Ground truth is compiler-backed indexes made at spike time only:
  rust-analyzer SCIP and scip-typescript over this repo at the spike's base
  commit.
- Part A samples callable definitions (Rust `function_item`, which covers free
  functions and methods; TypeScript `function_declaration`,
  `generator_function_declaration` and `method_definition`) in files changed by
  the last 40 first-parent merges into staging that have at least one reference
  outside their file per SCIP, in sorted-hash order to 60, with at least 12 in
  `mod.rs`, `lib.rs` or `index.ts`. Type, struct, enum, field, variant and module
  definitions have no "caller" and are out of the sample; arrow-function bindings
  are named as a gap. `local N` symbols are excluded (both indexers reuse the
  index across scopes), and `.svelte` / Svelte-language documents are out of both
  sides. The sort key is the FNV-1a 64-bit hash of `relative_path:line` (the
  0-based SCIP start line); module-root definitions are taken first (to the 12
  quota) and the rest filled in hash order to 30 per language. A "reference" for
  the truth side is any SCIP occurrence of the symbol outside its defining file
  (rust-analyzer and scip-typescript emit role 0 for all references, so a call
  and an import are not separable in the ground truth).
- Part B runs the default review flow over the planted-break PRs and grades the
  findings blind against the fixtures.

## Verdict

Part A measured (2026-12-19, ground truth rust-analyzer 1.98.0 SCIP and
scip-typescript 0.6.2 over the spike base 7c281bdd0, sampling window = the last
40 first-parent merges into `origin/staging`):

| language | pooled caller-file precision | pooled caller-file recall | module-root precision | sample | ambiguous |
| --- | --- | --- | --- | --- | --- |
| Rust | 1.00 (84/84) | 0.59 (84/143) | 1.00 (12 defs) | 30 | 9/30 |
| TypeScript | 0.97 (29/30) | 0.60 (29/48) | n/a (no `index.ts`) | 30 | 10/30 |

The TypeScript precision row counts the same file set on both sides. 26 of the
27 false positives in the naive count are `*.test.ts` files, which
`desktop-ui/tsconfig.json` excludes from the scip-typescript ground truth while
the spike parses them; over all returned files precision is 0.52 (29/56). The
naive figure is kept only to name that cause. TypeScript recall is 0.60, and is
at most 0.74 if test files are counted on both sides.

Per-symbol means (reported, not gating): Rust 1.00 precision / 0.63 recall;
TypeScript 0.49 precision (naive file set) / 0.43 recall. The module-root
stratum is all Rust `mod.rs`/`lib.rs` — this repo has no `index.ts` — so its 12
sampled definitions carry the module-root gate.

**No-go — part A fails.** Recall is below the committed 0.75 for both languages
(Rust 0.59, TypeScript 0.60 and at most 0.74 with test files counted on both
sides); TypeScript precision is 0.97 with matched file coverage. The dominant
cause is the spike's single-definition name matching: a reference is returned
only when the name has one definition in the repo, so any name defined more than
once (`new`, `path`, `state`, `constructor`, `reset`, …) loses every caller. The
spike never built the import half of the resolution rule (lines 23-26 above), so
this no-go measures single-definition matching only. The sampling hash does not
change that: recall is 0.50 over all 1281 Rust candidates, and only 46 of 500
resampled hash orders reach 0.75 (median 0.52). The spike also extracts only
`call_expression` references, which misses calls inside macro invocations (Rust
`assert_eq!`, `format!`, …) that tree-sitter leaves as token trees. The no-go
cuts ER-134, ER-135, ER-136, ER-137 and ER-138; part B never runs.

- Both parts pass: go — build the caller facts into the review flow.
- Part A passes and part B fails: partial go — keep ER-134 and ER-136 (the index
  and the on-demand query), cut ER-135, ER-137 and ER-138.
- Part A fails: no-go — cut ER-134, ER-135, ER-136, ER-137 and ER-138.

## Considered Options

- **tree-sitter versus an LSP versus ctags plus ripgrep.** The LSP is accurate
  but heavy at run time; ctags plus ripgrep is cheap but the text-match
  references were already shown to fail. tree-sitter is accurate enough and
  self-contained.
- **Indexing the whole repo versus on-demand.** On-demand is the fallback if the
  index is too big or too slow to build; the spike measures that.

## Consequences

- Caller facts, if built, feed reach and the review flow from a regenerable cache
  the way risk-rules does, so no language server is installed per language at run
  time.
- The targets are fixed before measurement, so a passing or failing number is a
  fact, not a threshold moved after the run.
- The spike code is throwaway and does not ship; only this ADR and the
  measurement record travel with the PR.

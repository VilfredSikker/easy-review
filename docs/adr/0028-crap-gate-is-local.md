# The complexity gate runs locally, not in CI

_Area: tooling._

_Superseded by ADR 0104._

The CRAP metric (`crates/er-crap`) derives half its score from coverage, so a threshold only means something once the suite measures the code under it. CI's `crap` job therefore invokes the tool with `--summary` and never passes `--fail-above`: it reports, and every pull request stays green. The failing gate is the local `just crap` recipe, which passes `--fail-above` and fails where the person who can lower the number is already looking at the function.

## Consequences

- Nothing in CI fails on the threshold, so a CRAP regression merges unless someone runs `just crap` locally — which costs a full `cargo llvm-cov` build, so it is a deliberate step, not a reflex. Read the CI report as a trend, not a check.
- The job still fails on `cargo test -p er-crap`, which covers the formula, the complexity analyzer, and the gate's positive and negative fixtures. That is the tool being tested, not the codebase being graded — do not switch it off thinking it is redundant with the report step.

## Choices that would surprise a reader

- **The complexity definition is fixed, so a score means the same thing on every run.** It is McCabe-classic: base 1, plus 1 for each `if`, `else if` and `if let`, each `for`, `while` and `loop`, each `match` arm including `_`, and each `&&` and `||`. `?`, `async` and `unsafe` add nothing. A closure counts toward its enclosing function, and a nested `fn` item is scored on its own. A file that does not parse is skipped. Changing any of these rules moves every score against the threshold.
- **Per-function coverage comes from line ranges, not LCOV function records.** The parser reads only `SF:` and `DA:` and intersects the analyzer's own function line ranges with the hit lines. `FN` names are mangled Rust symbols, and line ranges avoid mangling entirely.
- **An analyzed path matches an LCOV path by suffix, in either direction.** LCOV paths are relative to where `cargo llvm-cov` ran, so either side may be the longer one. When several `SF:` sections match (two crates each with a `lib.rs`), the longest wins, so the result does not depend on hash-map order.
- **A function with no coverage data scores 0%.** This matches cargo-crap's `--missing pessimistic`, and it is why `--path` should be scoped to the crates the coverage run measured.
- **`tests/`, `benches/` and `examples/` are never scored**, as in cargo-crap's default exclusions. That code exists to cover production code, and scoring it would only add 0%-coverage noise.
- **The source walk does not follow symlinks.** It uses the directory entry's own file type, so a symlinked file or directory is skipped and a link cycle cannot recurse forever.

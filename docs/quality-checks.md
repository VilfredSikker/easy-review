# Quality Checks

Dev-process tooling that keeps this codebase's own risk low: the **negative-test
convention** and **mutation testing**. Both prove behaviour; neither is a score
chased in CI.

## Negative tests

Tests that assert **failure behaviour**, so the suite proves things break when
they should:

- **Gates** — known-bad input must be rejected and known-good input must pass.
  `crates/er-lint-gate`'s tests are the canonical shape: a spawn outside the
  allowed crates produces an error diagnostic, and one inside them produces
  none.
- **Rust error paths** — `Result`-returning tests with
  `assert!(matches!(res, Err(..)))` or `assert!(run(&opts).is_err())`;
  `#[should_panic]` where the failure is a panic.
- **TS** — `expect(...).rejects.toThrow()` under `bun test` (desktop-ui imports
  from `"bun:test"`, not vitest).

Keep fixtures hermetic: hand-written input that the tests assert exact values
against, so editing it without updating the expectations fails loudly.
`crates/er-lint-gate/tests/fixtures/clippy.jsonl` is one; the parser tests pin
its files, lines and dedupe counts. That is the point.

## Mutation testing

Mutation testing injects small bugs ("mutants") into the code and re-runs the
suite: a surviving mutant means a weak test. **Mutation score** = fraction of
mutants killed.

```bash
cargo binstall cargo-mutants   # once
just mutants                   # mutate er-core and er-store; HTML report in mutants.out/
just mutants er-agent          # mutate the crates named instead; not recorded
just mutants-stale [days]      # age of the last run; exits 1 when stale (default 30)
```

The default targets are er-core, which holds the pure rules and fast IO-free
tests, and er-store, which holds the stored formats, where a surviving mutant is
a real risk. er-service's tests spawn actors and fake agents on timeouts, so its
survivors are mostly timing noise. cargo-mutants runs only the mutated crate's
own tests; `--test-package` widens that when a crate's behaviour is tested
elsewhere.

**Deliberately not scheduled** — a run recompiles the crate many times, so it
is expensive and stays on demand. `just mutants` with no crate named stamps the
run date into
`quality/mutants-last-run.txt`; `just mutants-stale` reports the age and exits 1
once the log is stale, or has never been stamped. That is the cue to run it
again. The score is informational; ratchet a minimum once a baseline is known
(target ≥ 50%).

Only exits **0** (every mutant caught) and **2** (mutants survived) stamp the
log. The recipe earns that distinction by testing the status inside an `if`,
which `set -e` exempts: cargo-mutants exits 2 when mutants survive — the usual
outcome, and the reason a baseline is wanted — while the justfile runs every
recipe line under `bash -eu`, so a bare invocation would abort before the stamp
ever ran. Anything else (a compile failure, a missing install) leaves the log
alone rather than recording a run that never completed. Survivors still fail the
recipe, so a freshly stamped log does not mean the run came back clean.

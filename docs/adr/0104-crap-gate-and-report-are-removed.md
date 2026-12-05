# The CRAP gate and report are removed for 1.0.0

_Area: tooling._

_Supersedes ADR 0028._

ADR 0028 kept the CRAP gate local and the report on the release PR into `main`.
The gate never ran in CI, the coverage baseline never got under the 30
threshold, so `just crap` failed every time it was run, and the CI report it
duplicated was not a gate. For 1.0.0 the tool is deleted with every wire-up
(`crates/er-crap`, the `crap` CI job, the `just crap` recipes); coverage-based
risk tooling may come back as
[cargo-crap](https://github.com/minikin/cargo-crap) with a baseline worth
ratcheting.

## Consequences

- The root `Cargo.toml` keeps `cognitive_complexity` off: nothing measures
  complexity for the repo now, and the lint needs a threshold to ratchet
  against.
- Mutation testing (`just mutants`) and the negative-test convention stay;
  neither depended on the CRAP tool.

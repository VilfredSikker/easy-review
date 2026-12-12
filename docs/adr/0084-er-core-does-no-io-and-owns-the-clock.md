# er-core does no IO and owns the clock

_Area: service-state._

`crates/er-core` holds the domain types and the artifact contract. The lint
gate keeps it pure, and keeps the one wall-clock helper in it, so these
decisions are made once for every crate.

## Choices that would surprise a reader

- **`er::core_io` bans files, processes, threads and channels in er-core, tests
  included.** A core test that needs a file belongs in the crate that consumes
  er-core. er-core and er-protocol each have a dependency allow-list.
- **er-protocol gets no source scan.** Its generator writes files; what keeps it
  a leaf is that it depends on nothing in the workspace.
- **Only `glob::glob` and `glob::glob_with` are banned.** They walk the
  filesystem; `glob::Pattern` and `MatchOptions` only match strings, which is
  pure.
- **`er::clock_copy` fails a second clock helper anywhere, tests included.**
  `crates/er-core/src/clock.rs` holds the one `now_epoch_ms` and
  `now_epoch_secs`, so the pre-epoch fallback and the integer width are decided
  once. The rule flags a function with one of those names and no parameter
  beyond `self`. It reads names, not bodies: a converter that takes a
  `SystemTime`, a formatter, an id built from the milliseconds and a monotonic
  `Instant` counter are not clock reads and keep their own names.

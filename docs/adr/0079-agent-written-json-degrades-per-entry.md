# Agent-written JSON degrades per entry instead of failing the file

_Area: storage._

Review sidecars are written by models, and models are sloppy in small ways: a negative line number, a free-form risk word, one malformed object in an array. A strict parse rejects the whole file, and a rejected sidecar shows as no review at all. So the deserializers in `crates/er-core/src/review.rs`, `crates/er-core/src/arbiter.rs` and `crates/er-core/src/validation.rs` give up on the smallest unit they can and keep the rest.

## Choices that would surprise a reader

- **A line anchor that is not a non-negative integer becomes `None`, a hunk-level anchor.** The annotated diff tags deleted lines as `[h<N> L-<old>]`, and models copy the negative number into `line_start`; a strict `Option<usize>` would reject and silently discard the whole review.
- **A findings array skips entries that fail to parse.** One malformed finding is lost instead of the review showing no findings at all.
- **An arbiter verdicts array skips entries that fail to parse.** Losing one verdict beats losing every grade in `arbiter.json`.
- **Validation outcomes skip entries that fail to parse,** for the same reason: one bad outcome must not discard the others.
- **An unrecognised risk level degrades to `Info`.** Models write words such as `moderate` or `unknown`, and losing a whole triage verdict over one adjective is worse than an imprecise tier.

## Consequences

- A dropped entry is dropped silently; nothing reports how many were skipped.

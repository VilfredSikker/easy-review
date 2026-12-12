# Three separate comment stores, private by default

_Area: comments._

_Amended by ADR 0053: a GitHub comment posts when created, so no local GitHub comment waits to be pushed._

A review produces three kinds of annotation that look alike but have different audiences, so each lives in its own file: `questions.json` for things you want answered, `notes.json` for instructions to an agent, and `github-comments.json` for the shared, two-way-synced GitHub review threads. Questions and notes are private, and no push path can reach them: separate files make privacy a property of which file the data is in, so a private review note cannot reach a pull request even when someone later adds a new push path or forgets a filter. `ai/annotation_store.rs` is the only reader and writer of the three files; every other module goes through it. Promote-to-comment (`ai::promote::promote_to_github`, reached through the `promote_to_comment` command) is the single deliberate crossing from private to shared, and it is always an explicit act by the reviewer.

## Considered Options

**One store with a `type` discriminator.** The obvious shape, and the one a maintainer will reach for on seeing three files of near-identical JSON. It was rejected because privacy would then depend on a filter applied on the way out — one missed filter, or one new push path, and a private note lands on a pull request.

## Consequences

The split is at the file level only: notes reuse the `PrivateAnnotation` struct with an `n-` id prefix, and both private stores share the desktop Notes panel. One struct behind two stores is deliberate — do not collapse the stores on the assumption that the shared struct and shared panel already make them one thing.

`crates/er-store/src/kinds/annotation_store.rs` is the only writer of the three files. `crates/er-core/src/promote.rs` is the only conversion from a private annotation to a GitHub write; there is no `From`/`Into` between `PrivateAnnotation` and the write types, and `er::comment_boundary` guards hand-built GitHub intents.

## Choices that would surprise a reader

- Notes reuse the `PrivateAnnotation` shape of questions, kept apart only by their own file and the `n-` id prefix, so anchoring, replies and staleness work on them unchanged.
- **`er::comment_boundary` counts only expressions, and its allow list only shrinks.** A struct definition, a destructuring `let NewLineComment { .. } = comment` and a `use` import name the type without building one, so they do not count; test code is exempt. The comment write types may be built only in the allow-listed boundary files, and an allow entry with no findings fails as stale.

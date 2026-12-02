# Code has no comments, and ADRs carry the why

The owner decided that code is the documentation and ADRs document decisions, so tracked code and config hold no inline comments and no doc comments, apart from the exceptions under Consequences: `crates/`, `desktop-ui/src` and its tooling, `scripts/`, the `justfile`, TOML files and `.github/`. A comment fails the way the docs did in the audit behind `docs/agents/writing-docs.md`, where 39% of checkable claims were wrong: it restates code that then changes under it, or it cites a review, plan or tracker the reader cannot reach. An ADR holds one decision in one place, and `just docs-check` fails when a reference to it stops resolving.

## Consequences

- Four kinds stay, because a tool reads them or a lint requires them: lint and tool directives with their reasons (ADR 0038), `// SAFETY:` notes on `unsafe` blocks (`undocumented_unsafe_blocks` is at deny), the filler that keeps an empty block past ESLint's `no-empty`, and the `# vX.Y.Z` after a SHA-pinned `uses:` line, which Dependabot reads to raise the pin.
- A justfile recipe's description lives in its `[doc]` attribute, which `just --list` prints, rather than in a comment.
- Lint-level reasons stay in Cargo `[lints]` tables, beside the lint they explain (ADR 0038).
- `config.toml.example` keeps its comments: it is user documentation, not code an agent reads.
- Nothing at the call site points to the reasoning. A reader who wonders why the code has its shape looks in `docs/adr/` or the module's agent doc, which cite the ADR by number.

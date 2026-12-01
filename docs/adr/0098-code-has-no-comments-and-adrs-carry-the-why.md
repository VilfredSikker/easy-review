# Code has no comments, and ADRs carry the why

The owner decided that code is the documentation and ADRs document decisions, so code in `crates/`, `desktop-ui/src` and `scripts/` holds no inline comments and no doc comments. A comment fails the way the docs did in the audit behind `docs/agents/writing-docs.md`, where 39% of checkable claims were wrong: it restates code that then changes under it, or it cites a review, plan or tracker the reader cannot reach. An ADR holds one decision in one place, and `just docs-check` fails when a reference to it stops resolving.

## Consequences

- Three kinds stay, because a tool reads them or a lint requires them: lint and tool directives with their reasons (ADR 0038), `// SAFETY:` notes on `unsafe` blocks (`undocumented_unsafe_blocks` is at deny), and the filler that keeps an empty block past ESLint's `no-empty`.
- Nothing at the call site points to the reasoning. A reader who wonders why the code has its shape looks in `docs/adr/` or the module's agent doc, which cite the ADR by number.

# Code has no comments, and ADRs carry the why

Code in `crates/` and `desktop-ui/src` holds no inline comments and no doc comments. The owner's decision: "We should have ADRs instead of inline comments. Code is the documentation and ADRs document decisions." A comment fails the way the docs did in the audit behind `docs/agents/writing-docs.md`, where 39% of checkable claims were wrong: it restates code that then changes under it, or it cites a review, plan or tracker the reader cannot reach, which is the shape `scripts/comments-check.sh` was written to catch. An ADR holds one decision in one place, and `just docs-check` fails when a reference to it stops resolving.

## Consequences

- Three kinds stay, because a tool reads them or a lint requires them: lint and tool directives with their reasons (ADR 0038), `// SAFETY:` notes on `unsafe` blocks (`undocumented_unsafe_blocks` is at deny), and the filler that keeps an empty block past ESLint's `no-empty`.
- Nothing at the call site points to the reasoning. A reader who wonders why the code has its shape looks in `docs/adr/` or the module's agent doc, which cite the ADR by number.

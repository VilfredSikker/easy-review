# A path takes one file kind: repo overrides first, then the first built-in match, cached per override table

_Area: findings._

## Context

The production diff stats split a change into production code and everything around it, so a reviewer sees how much of an AI's change is real code; the diff header's code count and the `kind:` filter ask for the kind of every file on every frame. A path often fits more than one kind. A snapshot under `__tests__/__snapshots__/` is both a test file and generated output, and a story under a docs folder is both a story and a doc. Counting such a file twice would make the totals disagree with the diff, so each path gets exactly one kind. A repo can also override the conventions with its `[file_kinds]` table, whose keys are paths, globs or file types and whose values are kinds.

## Decision

- **Overrides first.** A repo's override table is consulted before any convention, with the same precedence risk rules use (an exact path, then a path glob, then a file-type glob; ADR 0048). An override can return a conventional kind to production, so a repo that commits a hand-written `dist/` can say so.
- **An override whose kind does not read is ignored**, and the path falls through to the next level and then to the conventions, rather than failing the config load. That is what ADR 0048 does for an unreadable tier.
- **Then the first built-in match, in a fixed order:** generated, storybook, test, docs, and production when none match. Generated comes first because generated output is noise for production accounting wherever it sits, including under a test folder.
- **A `test_` prefix counts only for `.py` files.** That is pytest's convention. In other languages the prefix names ordinary code, such as a Rust module named test_helpers that a crate builds into production, so a prefix rule for every language would move real code out of the production count.
- **The kind is a pure function of the path and the override table, so it is cached per table.** The rules are private to the table, so they cannot change under its cache; a changed table is a new value with an empty cache, and two tables compare equal on their rules alone. The cache holds a fixed number of paths, more than any one diff shows, and is cleared whole when it fills rather than evicting, so a session that moves between branches refills it instead of growing without end.

## Consequences

- Reordering the checks changes which kind a path gets, and so the production totals every front end shows. A test pins that a snapshot under a test folder stays generated.
- A new test-naming convention for another language needs its own suffix or folder rule, not a wider prefix rule.
- A cleared cache costs one reclassification per path on the next frame.

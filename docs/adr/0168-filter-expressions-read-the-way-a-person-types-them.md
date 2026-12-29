# Filter expressions read the way a person types them

_Area: front-ends._

## Context

The file filter is one comma-separated expression. Both front ends parse it with the same function in `er_core::filter`, and the filter history keeps its text. It is typed live, so a half-written or slightly wrong expression has to keep meaning what the person meant. An expression that empties the list without saying why reads as a broken filter.

## Decision

- **A segment with no glob character is a substring of the path.** Without `*`, `?` or `[`, a segment matches any path that contains it, in any letter case, so `Regi` finds a registry file anywhere in the tree without `*Regi*`. The whole path is searched, which covers the basename too. A segment with a glob character stays a glob and matches the whole path, so `*.ts` does not match `a.tsx`.
- **The comma also separates the values of a `risk:`, `importance:` or `kind:` list.** An unsigned segment after such a rule joins it when it reads as one of the rule's values, so `-kind:test,docs` hides both kinds. It does not hide tests and then show every path containing `docs`. Any other segment, and any signed one, starts a new rule with its own sign: `-risk:info,auth` hides info-risk files and keeps paths containing `auth`.
- **A list value that does not read is dropped, never turned into a substring.** As a substring it would match no path and empty the list with no reason given. A first value that fails does not strand the values after it, so `kind:bogus,test` still selects tests. The prefixes match in any letter case.
- **Each list reads its own source.** `importance:` reads the repo's declared risk tiers, so it can rank a diff no review has run against; with no rules every path is `ai` (ADR 0048). `risk:` reads the review, and a path the review has not rated never matches it. `kind:` applies the repo's file-kind overrides, so it agrees with the kind counts the header shows.
- **The visible list is the filter, then the search, then the unreviewed-only toggle**, each a pure step in `er_core::visible_files`, so every front end that reads the published tab content lists the same files. The reviewed and total counts are taken over the files the filter keeps, before the search and the toggle, so typing a search does not move the progress count.

## Consequences

- A typo in a list value narrows nothing. The cost is a filter that does less than asked; the alternative was a filter that hides everything. So the parse also returns each segment it could not read, a first list value or a glob that does not compile, and both front ends name them: the TUI at the end of its filter notice, the desktop under the filter box.
- A name that is both a list value and a path fragment reads as the value while a list is open. To mean the path, sign it (`+docs`) or put it before the list.
- The `backend` preset includes `*.ts`, as `frontend` does, because TypeScript runs on both sides.

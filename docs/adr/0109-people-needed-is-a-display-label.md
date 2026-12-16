# People needed is a display label

_Area: findings._

A reviewer facing more changes than they can read wants to know which ones need a person at all, and which need two. **People needed** answers that per tab, as one of no person, one person, two people or unknown, from the triage, the changed paths, the author and per-repo rules. It is display only: it never blocks approve or merge, never reorders a list, never changes a score and never posts to GitHub. A label that gates or sorts would have to be right; one that is read can be wrong in a way the reader sees and overrules, so it can ship before the rules that sharpen it.

## The rule

It is computed in er-core (`crates/er-core/src/people_needed.rs`), so the desktop pill and the TUI line read one answer. In order:

1. No triage, no label.
2. The base comes from triage's approximate risk: high is two people, medium is one, low is none when reach is isolated or contained and one when it is broad or unknown, and info is unknown.
3. Sensitive evidence (`TriageSensitive::is_flagged`) raises it to at least one person. A sensitive reason with blank evidence does not count, the same bar the security routing uses.
4. A changed path that matches a repo's `always_human` rule raises it to at least that rule's value; when several rules match, the strongest wins. Only `two` means two people; any other value, a typo included, means one, so a mistake never lowers the label.
5. Paths that could not be checked against `always_human` rules leave it at least one person. With no rules there is nothing to check.
6. With no trusted-author list the label is at least one person. On a configured list, an author who is not on it, or an unknown author, moves it one step up, capped at two. Unknown stays unknown.

So "no person" needs a low-risk change with narrow reach, no sensitive evidence, no matching rule, and a trusted author. Until a repo has a trusted list, no label is "no person".

## Choices that would surprise a reader

- **The sensitive floor replaces a separate "needs a person" triage field.** Triage already cites sensitive evidence; a second flag would mean a prompt change and golden churn for a signal the first one carries.
- **Rules are lenient and live in the config.** The `[people_needed.<repo>]` section of `config.toml` (ADR 0005) is parsed like a risk rule: a wrong type costs that one entry, not the load. The repo key is the rules key the `[risk]` and `[file_kinds]` tables use (the remote's repo name, slugged). The section has no Settings form. The desktop's `annotations(tab)` version includes the settings revision, so a config edit refreshes the label; the TUI reads the same rules from the settings view it draws with.
- **It shows on the tab only.** The triage card and the TUI AI summary have the triage it needs; the status path, the sidebar and the inbox do not.

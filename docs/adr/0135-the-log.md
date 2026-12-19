# The Log

_Area: front-ends._

The Log shows a tab's review items and the commits between them in time order, each item with the code at the time and the events since. The words, where it is built, where it is shown, and how a commit names an item had to be settled before the code so later tasks are mechanical.

## Decision

- **Changed since is computed on every read, in memory.** Compare the item's stored code at the time, line by line, with the text at its reattached place, trimming trailing whitespace only: CRLF and trailing spaces are not a change, indentation is. The stored text is `line_text`; when it is empty and the item covers one line, `line_content` is used, and an older multi-line item reads false. A row whose current text er cannot read, such as a document anchor on a remote tab, reads false, never true, and a Detached item never reads changed since. The "code at the time" rule is shared with the handoff: `line_text`, else `context_before + line_content + context_after`, and "no saved code" only when all are empty. Nothing is written back (ADR 0114), and this needs no local commits, so it works on remote PR tabs. The commit that made the change is filled only where blame runs (local tabs), lazily.
- **The Log is built in er-service.** A new resource, `log_resource`, has its wire type in er-protocol and moves its version with the AI section (ADR 0072). er-engine is drained (ADR 0098) and the TUI reads the service (ADR 0073), so a TUI Log can read the same builder later; this goal builds no TUI Log, and the desktop renders the resource.
- **The Log is a main view.** `"log"` joins `MainViewMode` beside `"export-review"`. In prose and UI it is "the Log", never "view mode", which CONTEXT.md keeps off Diff mode. It gets no right panel tab: the Comments tab's status filter is the panel's share.
- **A commit names an item in two ways only.** One is `resolved_by_commit`, written by `pr_feedback_resolve` (ER-73). The other is an `Er-Item: <id>` trailer. The commits er loads carry the subject only, so the git log format gains `%(trailers:key=Er-Item,valueonly,separator=%x2C)` and `CommitInfo` gains an `er_items` list of the values, defaulting to empty; on a PR tab the same trailer is parsed from the gh commit's message body. A trailer only adds a `linked_commit` event and never resolves, dismisses or changes a status, because commit text on a PR is written by others. An id that matches no item in the tab is dropped silently, and one commit may carry several trailers. No link comes from a commit touching the item's lines (ADR 0010: lost is better than wrong). L2b's `lines_changed` stays a separate event kind and is not called a link.

## Owner answers (2026-12-19)

- **Four new optional stored fields, each skipped when empty, with no version bump** (precedent: `blob_id`, ADRs 0114 and 0056). `commit` and `line_text` go on `PrivateAnnotation` and `GithubComment`; `resolved_at` and `resolved_by_commit` go on `PrivateAnnotation`. `commit` is the head sha the item was written against, from `DiffOids.head` or `PrSection.head_oid`. `line_text` holds every line from `line_start` to `line_end`; today only the first line's text is kept, so a multi-line item cannot show its full code at the time. Resolves have no time or commit today, so the Log cannot order them and ER-73 needs a commit ref. An older build that rewrites the file drops these fields, as it does with `blob_id`. This is hard to undo once agents rely on the fields, so the owner decided it. Without stored text the Log and the handoff cannot show what an item was written against after a force-push.
- **Findings stay unresolvable over MCP.** The server refuses on purpose, and the owner kept that refusal.
- **"Copy as prompt" replaces Send to agent** in the same PR that removes Send to agent, so no note loses its action in between.

## Considered Options

- **"Modified" and "saved code".** Rejected: "modified" is vague about what moved and "saved code" restates the stored form. **Changed since** names the condition, and **Code at the time** names the content the Log and the handoff show.
- **A stored status flag.** Rejected: it would need a write on every read, which ADR 0114 forbids, and it would not work on remote tabs. A diff-hash comparison only says the diff moved, not whether these lines differ.
- **Build the Log in desktop TypeScript.** Rejected: it would leave the TUI with no builder to read later and put a derived rule in one front end. er-service is where shared derived state belongs (ADR 0073).
- **A right panel tab.** Rejected: the Comments tab already carries the status filter, and the Log is a place to work like Export.
- **Guess a link from a commit touching the item's lines.** Rejected: ADR 0010's rule that lost is better than wrong.

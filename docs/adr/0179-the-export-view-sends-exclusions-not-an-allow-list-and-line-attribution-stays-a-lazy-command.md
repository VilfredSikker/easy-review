# The export view sends exclusions, not an allow-list, and line attribution stays a lazy command

_Area: desktop-protocol._

## Context

Two desktop features read more than the page knows about, and both look as though they could be folded into ordinary resource reads (ADR 0072). The Export view chooses which review items leave the app, but the page does not list every item the engine exports. "Mark lines" shows which commit last touched each line, which takes a git call per file.

## Decision

- **The Export view sends the items it leaves out.** The page view leaves out some items the engine still exports. An allow-list built from what the page sees would drop those without a word. So the page sends exclusions, and the desktop turns them into the engine's allow-lists against the tab's whole AI state. A toggle the page leaves unset keeps the engine's default.
- **The page counts exported items from the rendered markdown,** because the page view does not list every exported item. It counts one `### … — <Kind> (` heading per item, so that heading shape is part of the contract between the renderer and the page, and a test pins it.
- **Line attribution is a command, not resource data.** ADR 0072 already keeps blame out of the published resources. What is added here is how it is cached and what it reads. Its cache key is the file's `cache_key` (ADR 0013) plus the resolved range's object ids, so a rebase that leaves a file's hunks byte-identical still re-attributes it. It runs only for the files the person asks about, on the blocking pool (ADR 0015).
- **Attribution reads the trees the view's diff compared.** A PR tab compares refs in PR Diff and Tour, and whenever its head is not checked out; a checked-out branch view reads its working tree; a History commit is read against its parent, and a root commit's lines are all its own. Staged and unstaged views are refused, since their lines have no commit yet.

## Consequences

- A new item kind the page hides is exported unless the page excludes it.
- A change to the export heading must change the page's counter in the same PR.
- Attribution adds nothing to the diff resource or its version, so marking lines never makes the page refetch a diff.

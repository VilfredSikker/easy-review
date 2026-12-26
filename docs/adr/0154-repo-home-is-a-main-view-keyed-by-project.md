# Repo Home is a main view keyed by project

_Area: front-ends._

_Amends ADR 0072._

_Amended by ADR 0161: Repo Home is the pages under the route `repo/[project]`, not a main view; the URL holds the project and the page, `"repo-home"` is no longer a `MainViewMode`, and the `repoHome` store is gone._

The desktop had only the per-PR Overview, which grew Memory, Analytics and Activity sections that belong to the repo, not to the PR. Repo Home gives each repository one page instead.

## Decision

- **A main view, not a tab.** `"repo-home"` joins `MainViewMode` beside `"log"` (ADR 0135), and the page holds the project it shows and its open tab as front-end state (ADR 0068). It does not open a tab, so no tab descriptor, tab key or view bucket is made for it.
- **It reads repo-keyed resources only.** Every resource it reads is keyed by the project's remote or root path, never by the active tab, and reaches the page by push like any other (ADR 0072). Switching the active tab leaves it unchanged, and it shows the same page whichever branch is checked out.
- **Single-user.** It has no teams, members, roles, invites, people pages, presence or "reviewed by a teammate". Pages taken from the team prototype keep only what one person's data can fill.
- **Repo files are mark-polled on the publish tick.** No production code runs a store watcher, so each publish stats `knowledge.json`, `activity.json` and the map cache of every repo a page holds, and moves only the key whose file changed size, modified time or inode. A command stamps at once; a write from another process, such as er-mcp or `er setup` in a terminal, shows within one tick. This was chosen over a production store watcher because it is smaller, it is the pattern memory and analytics already follow, and one tick is within the delay ADR 0072 accepts.
- **The default branch's head is read on the tick.** For each repo a page holds, the tick reads the default branch's commit with one `rev-parse`. When it moves, the knowledge freshness generation and the Knowledge keys move, a map re-extract is queued, and a repo setup already checked is checked again. It journals one `watcher` entry, with the changed files as its subjects, only when one of those followed it: a routed file of a knowledge doc changed, the map queue took the move, or a setup check ran again. A commit on any other branch moves nothing.
- **Storage is one file per kind.** Knowledge is one `knowledge.json` and memory one `memory.json` in managed storage, so the page never names a file per doc or per entry, whatever the design's copy says.

## Considered Options

- **A tab kind for the repo.** A tab is a review target with a diff, and every tab-keyed resource would need an empty case for it. A repo tab would also be saved in `tabs.json` and restored, and two could be opened on one repo.
- **Keep growing the per-PR Overview.** Its sections would change with the active tab although their data does not, and a repo with no open PR would have nowhere to show them.

## Consequences

- Each Repo Home page is a route folder under `repo/[project]`, and its layout draws the header and the page links; a new page adds a folder, with no registry to update.
- A repo-scoped write reaches the page on the next publish tick rather than at once when it comes from another process.

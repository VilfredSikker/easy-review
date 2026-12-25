# Repo Home is a main view keyed by project

_Area: front-ends._

The desktop had only the per-PR Overview, which grew Memory, Analytics and Activity sections that belong to the repo, not to the PR. Repo Home gives each repository one page instead.

## Decision

- **A main view, not a tab.** `"repo-home"` joins `MainViewMode` beside `"log"` (ADR 0135), and the page holds the project it shows and its open tab as front-end state (ADR 0068). It does not open a tab, so no tab descriptor, tab key or view bucket is made for it.
- **It reads repo-keyed resources only.** Every resource it reads is keyed by the project's remote or root path, never by the active tab, and reaches the page by push like any other (ADR 0072). Switching the active tab leaves it unchanged, and it shows the same page whichever branch is checked out.
- **Single-user.** It has no teams, members, roles, invites, people pages, presence or "reviewed by a teammate". Pages taken from the team prototype keep only what one person's data can fill.
- **Storage is one file per kind.** Knowledge is one `knowledge.json` and memory one `memory.json` in managed storage, so the page never names a file per doc or per entry, whatever the design's copy says.

## Considered Options

- **A tab kind for the repo.** A tab is a review target with a diff, and every tab-keyed resource would need an empty case for it. A repo tab would also be saved in `tabs.json` and restored, and two could be opened on one repo.
- **Keep growing the per-PR Overview.** Its sections would change with the active tab although their data does not, and a repo with no open PR would have nowhere to show them.

## Consequences

- `App.svelte` needs its own branch for the mode; without one an unknown mode falls through to Export.
- A repo-scoped write reaches the page on the next publish tick rather than at once when it comes from another process.

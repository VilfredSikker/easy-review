# Viewer preferences live in local storage, and choices that name one review's items live in memory

_Area: front-ends._

## Context

How a reader likes to look at a diff is not a property of the repository, and config is global managed storage that the service owns (ADR 0005). The desktop also holds a second kind of choice: one that names items of a single review, such as a finding left out of an export or a reviewer's login. The question for each is what remembering it would cost when it reappears somewhere it was never set.

## Decision

- **Presentation preferences live in the webview's local storage.** Diff view mode, wrap and compact lines, comment visibility, hiding reviewed files, panel widths and collapsed panels, the merge method, "always open a PR here" and the export's category toggles are kept there. A write is best effort: storage can be missing or full, and the choice still applies for the session.
- **Filters are remembered by what losing sight of something would cost.** The Comments tab's kind filter is a reading preference and persists. The severity tile, "show resolved" and the Gate override are held in memory only, because a remembered one would hide findings in a review it was never set for. Choosing the review's own default Gate clears the override, so the Gate follows the review again when an arbiter regrades it.
- **A choice that names one review's items is never written down.** Export exclusions are held in memory per tab. The Comments author filter holds one login and the tab it was set on, and reads as unset on any other tab: a login carried to another PR would empty the panel for no visible reason.
- **The Inbox's filters live in a store outside the page component,** so leaving the page and coming back lands on the same filters.
- **Hiding reviewed files is done on the page.** The engine's unreviewed-only filter would rebuild the file list on every checkmark.

## Consequences

- Preferences do not follow the person to another machine or another webview profile.
- A new filter has to be placed on one side of this line on purpose. One that names items of a review, or that would hide findings in a review nobody has looked at, stays in memory.

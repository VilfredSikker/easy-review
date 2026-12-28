# Settings pages search the copy their rows render and check their own writes

_Area: front-ends._

_Amended by ADR 0219: a refused risk rule edit now answers with its reason, so the page no longer reads the table back, and the Inbox group switches send one batch patch._

## Context

Settings in the desktop is a set of tabs whose rows sit several components deep under hand-built layouts, with a search box over all of them. Its writes go to the settings actor as patches. The actor publishes a write before its save lands and rolls it back if the file refuses it (ADR 0069). A patch that was accepted therefore says nothing about whether the value is now in effect, and the reply carries no reason for a refusal.

## Decision

- **The search reads one copy table.** The search runs in two places: each mounted row filters itself on the text it renders, and the tab navigation counts matches on tabs that are not mounted. Both read the labels, descriptions and keywords in `desktop-ui/src/lib/components/settings/settingsSearch.ts` and the same layout table, so a count never points at a tab whose rows hide the match. A row that words itself inline drifts from the count.
- **The query reaches rows through context,** not props, because the rows sit under hand-built layouts at different depths.
- **A section shows while any of its rows matches,** and shows every row when its own title or keywords match. A section the search hides stays mounted, with `hidden`, because a row can report the match that brings its section back only while it is mounted.
- **The General tab renders every engine field no hand-built layout claimed,** so a section or key the engine adds still lands somewhere visible. The Inbox page groups the engine's flat notice kinds itself, since the grouping is a reading aid the TUI does not share, and a kind it does not name goes to Other.
- **The risk rules page checks before sending and reads back after.** It refuses what it can before the patch: an empty pattern, an unknown tier, a project rule with no repo open, a pattern that already has a rule. After the write it loads the rules again. A rule that is not there with its tier was refused, for example because its glob does not compile, and the page says so.
- **A group switch that has no batch key sends one patch per row that has to change, in order,** so each write sees the one before it.
- **The page shows its loading skeleton only on the first load.** The rule table loads on open and after a rule edit, not on each snapshot, because it counts the changed files of the active tab. The loading flag is cleared once and never set again: setting it swaps the scroll container for a skeleton, and every pick in the AI tab would scroll the page to the top.

## Consequences

- A new settings row needs its copy in the shared table, or search will count it wrong.
- A write that the page cannot read back reports success when the patch is accepted, even if the save is refused later. The view then shows the rolled-back value with no message. Where a refusal matters to the person, the page has to read back, as the risk rules page does.

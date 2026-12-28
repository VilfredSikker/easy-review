# A summary counts and lists what the surface it summarises shows

_Area: front-ends._

## Context

Several desktop surfaces summarise records another surface lists. The Overview repeats the right panel's findings, the merge box and the tour; the right panel's tabs, its collapsed rail and the display menu count the threads and findings the diff draws. A count that disagrees with the list a click lands on teaches a reader to distrust both. A list that is quietly shorter than its badge does the same. These rules lived only as comments in the components.

## Decision

- **A summary reads the model of the surface it summarises.** The Overview's findings go through the right panel's own view builder, under the same Gate. Its merge line reads the merge box's model, so the two cannot disagree. A new count on a summary comes from the same source as the list it points at, not from a second filter written beside it.
- **GitHub threads are counted from the diff's copy.** The comment counts and the Comments tab merge the threads the diff's hunks carry with the tab's thread list and then apply the diff's own hide filters (resolved, outdated, hide all). A thread the diff hides is not counted as shown.
- **A severity tile counts what clicking it would show.** Tile counts are taken over the placed findings before the Gate and the tile filter. The panel then says how many open findings the Gate holds back, so a short list names its reason.
- **The Findings tab scopes to the diff's reviewer filter,** and the tab counts and the collapsed rail are taken over the same scoped list.
- **The Overview keeps resolved findings, dimmed, and has no severity filter.** It reads as a record of the review, not a shrinking to-do list; the right panel is where the filtering happens.
- **An empty bucket says where the artifacts are.** Artifacts belong to the view that made them (ADR 0004). When this view's bucket is empty and the other view's is not, one card names what the other view holds, in place of four empty sections. A tour is judged by whether it is available here, because a tour is reused across views on a matching diff (ADR 0025). Promote is offered only on the PR diff view, because a GitHub comment belongs to the PR.

## Consequences

- The Overview depends on other features' models. A change to the Gate, the merge box or the findings panel changes it too, and that is intended.
- A summary that wants a count no list shows has to add the list, or say in the UI what it counts.

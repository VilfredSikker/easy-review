# The handoff packet quotes every item line

_Area: agents-jobs._

Copy as prompt (ER-71) turns the items a reviewer picked into one prompt for an outside agent, built in `crates/er-core/src/handoff.rs`. The item text in it comes from reviewers, AI reviewers and GitHub users, so it must not read as part of the task. er writes every line of the packet's structure, each item's Ask among them. Every line taken from an item or its code starts with `> `, after each line separator is turned into a newline and control, zero-width and bidirectional characters are dropped. Names and paths written inline are flattened to one line with their backticks replaced. So a line that does not start with `>` is er's, whatever an item says. The Ask is a fixed sentence per kind (note, question, GitHub comment, finding) rather than the item's own words. That way a finding or a comment cannot pose as what the reviewer asked for. The packet is capped at 48 KB, and items past the cap are left out whole, in order: the packet's footer and the toast both say how many.

## Considered Options

- **Begin and end markers around each item, with the marker token rewritten inside the text**, as repo memory does (ADR 0131). Rejected here: a packet holds many items from many authors, each with its own nesting, and a line-prefix rule is one check for the whole packet instead of a token search per item.
- **The reviewer types one ask for the whole packet.** Deferred: it needs a field the card actions do not have. The fixed Asks work for a single card and for the Export page's selection.

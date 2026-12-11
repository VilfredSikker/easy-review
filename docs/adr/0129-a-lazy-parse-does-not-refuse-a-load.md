# A lazy parse does not refuse a load

_Area: service-state._

_Amends ADRs 0050 and 0071._

A load is applied only over the content it started from (ADR 0071), and a lazy parse moved the diff section's revision. So on a diff over the lazy-parse threshold, a page that asked for hunks while a mode switch loaded had the switch refused as moved whenever a parse landed during the switch, which opening Tour from the Overview made likely. A lazy parse that expands nothing no longer counts toward the generation a load is checked against. A load that fetches parses the raw diff again, and one that keeps the section reads its files but none of what the parse changed beyond them. An expanding parse, a compaction and a context fetch still count, because a load carries the expanded set and the context counts from the content it started from.

A Tour switch that keeps the diff (ADR 0050) takes the section held when it lands, when that section is the kept one plus lazy parses, so the parsed files carry over and the diff's revision never goes back. The load placed its annotations over the kept stubs, so the switch places them again on the files it carried, as a parse does.

## Considered Options

- Hold the page's hunk requests until a pending switch lands. Rejected: the other `ParseFiles` callers and a parse already in flight would still race the switch.
- Resend the refused switch only. The desktop route still does (up to three times), since a watcher refresh can race a switch too, but nothing bounds how many parse batches land meanwhile.

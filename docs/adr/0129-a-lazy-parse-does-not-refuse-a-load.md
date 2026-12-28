# A lazy parse does not refuse a load

_Area: service-state._

_Amends ADRs 0050 and 0071._

A load is applied only over the content it started from (ADR 0071), and a lazy parse moved the diff section's revision. So on a diff over the lazy-parse threshold, a page that asked for hunks while a mode switch loaded had the switch refused as moved whenever a parse landed during the switch, which opening Tour from the Overview made likely. A lazy parse that expands nothing no longer counts toward the generation a load is checked against. A load that fetches parses the raw diff again, and one that keeps the section reads its files but none of what the parse changed beyond them. An expanding parse, a compaction and a context fetch still count, because a load carries the expanded set and the context counts from the content it started from.

A Tour switch that keeps the diff (ADR 0050) takes the section held when it lands, when that section is the kept one plus lazy parses, so the parsed files carry over and the diff's revision never goes back. The load placed its annotations over the kept stubs, so the switch places them again on the files it carried, as a parse does.

## Considered Options

- Hold the page's hunk requests until a pending switch lands. Rejected: the other `ParseFiles` callers and a parse already in flight would still race the switch.
- Resend the refused switch only. The desktop route still does (up to three times), since a watcher refresh can race a switch too, but nothing bounds how many parse batches land meanwhile.

## Which files a lazy diff parses up front (2026-12-27)

A raw diff over `LAZY_PARSE_BYTES` is not parsed whole: a fast header scan records each file's path, status, counts and byte range, and the files are built from that. The first lazy mode left every file a header-only stub parsed on demand, so even a three-line change in a large diff rendered only after a lazy round trip. Parsing every small file up front would bring back the cost lazy mode exists to defer, in the case that triggers it most: a codemod or formatting sweep that touches thousands of small files.

- **A compacted file stays a stub, and every other file is parsed up front, unless the diff has too many files.** A file is compacted when it matches a compaction pattern or has more changed lines than `max_lines_before_compact`, and it waits for an expand. The rest are parsed eagerly so they render at once, unless the diff holds more than `MAX_EAGER_LAZY_PARSE_FILES` files; then the small files stay stubs as well. Ordinary review diffs are far below that, so in practice only compacted files wait, and a sweep behaves as the first lazy mode did.
- **A file the person expanded in this session is always parsed and never compacted again.**
- **The header scan counts each line's real length, terminator included.** One byte per newline undercounts every CRLF line, drifts the offsets that the filters and the per-file parse slice by, and can land an offset inside a multi-byte character.
- **A file's section is sliced with `str::get`,** so an offset that is stale or drifted anyway yields an empty section instead of a panic in the event loop.
- **A lazy hunk parse is retried once, and only an accepted parse can answer "no hunks".** On the desktop, a parse refused because the diff moved under it is sent once more. A stub still unparsed after that answers stale, so the page asks again. Only a stub that an accepted parse left empty answers with no hunks, which is what stops the page asking; answering empty for a refused parse would leave the file blank for good.

The thresholds are tuning, not format: changing them moves no stored data.

# Reference highlight is a lexical match, Cmd+click always opens the usages, and a click never closes or diverges from the search bar

_Area: front-ends._

Clicking an identifier in the diff highlights its other occurrences, and Cmd+click lists them in a popover. The Cmd+F search bar marks its matches through the same query, so one click in the diff reaches both. The diff spans many languages, holds only fragments of each file, and the app runs no language server.

## Decision

- **Matching is lexical.** An identifier is a run of `[A-Za-z0-9_$]`, matched on word boundaries with exact case, so `foo` never lights up `foobar` and `$state` and `snake_case` match whole. A run of digits alone is not an identifier. The search bar shares the pipeline but matches substrings with smart case: a query with an uppercase letter matches case-sensitively.
- **Cmd/Ctrl+click on an identifier always opens the usages popover,** whether or not the search bar is open, because the popover is the point of the gesture.
- **While the bar is open, a click never closes, clears or contradicts it.** A plain click on an identifier sets the bar's query instead of toggling the highlight, so the bar and the highlight show the same thing, and a click on no identifier, with or without Cmd, does nothing. With the bar closed, a plain click toggles the highlight and a click elsewhere clears it.
- **A long selection is not a search prefill.** Only the selection's first line is taken, and past a short limit it is almost always an accidental sweep; cutting it would search for a different string, so the bar keeps the active identifier instead.
- **A usage's context never crosses a hunk.** Adjacent hunks sit together on screen but not in the file. A usage is found again by file, hunk and line index, because every line of a collapsed file shares one placeholder row.

## Consequences

- A highlight can light up a different symbol with the same name, a shadowed variable or a word in a comment. That is the price of needing nothing but the text on screen.
- While the bar is open, clicking the highlighted identifier again does not switch the highlight off; the bar's close button and Escape do.

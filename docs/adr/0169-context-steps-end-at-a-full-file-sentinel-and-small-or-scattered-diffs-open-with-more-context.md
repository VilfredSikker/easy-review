# Context steps end at a full-file sentinel, and small or scattered diffs open with more context

_Area: front-ends._

A person widens or narrows a file's context one step at a time, and a file can open already widened. The TUI steps context through the service, and the service and the TUI must agree on the steps and on the automatic pick, so both live in `er_core::diff`. Git has no "whole file" value for `--unified`, but it takes any number, and a number larger than the file yields the whole file as one hunk.

## Decision

- **"The whole file" is a sentinel number, `FULL_CONTEXT`, passed to git like any other.** It is the last of the context steps, whose first step is the default context, so stepping up always ends at the whole file and stepping down always ends at the default.
- **A small diff opens with more context.** A size ladder picks the count from the number of lines in the file's hunks: the smaller the diff, the more context, up to the whole file for the smallest. A diff past the ladder opens at the default.
- **A scattered diff moves one tier up the ladder.** Many small hunks read better with more context around them, so a file with four or more hunks takes the next larger count.
- **Some files get no automatic pick.** A compacted file is a stub until a person expands it, and an added file that is one hunk already shows the whole file. The automatic pick is also off when `display.auto_context` is off.

## Consequences

- A file longer than the sentinel would show cut context at the last step. No reviewed file is expected to reach it.
- The ladder's limits are tuning that changes no stored data, so they can move freely, but they move for every front end at once.

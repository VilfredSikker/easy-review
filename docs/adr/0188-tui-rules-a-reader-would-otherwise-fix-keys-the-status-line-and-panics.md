# TUI rules a reader would otherwise fix: keys, the status line and panics

_Area: front-ends._

## Context

The TUI reads the service in-process and draws one status line (ADR 0073). Several of its rules look like oversights and invite a tidy-up that would bring back the bug each one closed. They fall into three groups: how a key is chosen, what the status line shows when two things land at once, and what a panic does to the terminal.

## Decision

### Keys

- **A key group that owns a key ends the search, even when its guard leaves nothing to do.** Normal mode tries its groups in a fixed order. A key with nothing to do in its group does nothing, rather than falling through to a later group that gives it another meaning.
- **A tab with no content takes only the tab keys and quit.** Keys are chosen from the drawn screen, and a tab that is loading or failed has none. It still takes `[`, `]` and Ctrl-q, the keys the table binds for them, so a tab that never loads cannot trap the person.
- **A rerun clears only when it can run.** A rerun asks to clear the last output first, then starts once the clear has landed, on the tab it was asked on. A review rerun on a diff with no file is refused before the clear, because it would delete the last review and then find nothing to review. A diff of only ignored files still clears: only the planner applies the ignore globs (ADR 0166), and it refuses after the clear.

### The status line

- **A refusal or an error is held until it has been drawn for its dwell, or a key is pressed.** A task's notice can land in the same tick as a refusal; an ordinary notice told meanwhile waits and then gets its own dwell, so the refusal is not replaced before anyone could read it.
- **One failure is said once.** A failed settings command answers twice, as an actor event and as a reply, and the event names no command. A failure seen from one side waits one second for its twin from the other, so the pair shows once, while the same failure from a second command shows again. The window only has to cover the event relay and a tick. A reply the loop words its own way still claims its event, so the raw text cannot replace the worded notice later.

### Panics

- **The hook restores the terminal only for a panic on the UI thread.** A panic hook runs for every thread, and the TUI is meant to outlive a dead worker: an actor, the watched-file reader or a probe can panic while the loop keeps drawing. A hook that restored the terminal for those would draw the rest of the session on the primary screen in cooked mode.
- **The hook stands down while `catching_panics` is true.** The service's planning worker catches a panic in a job and answers it as the run's error, and it sets that flag on its own thread while it does, so a caught planning panic leaves the terminal alone and says nothing of its own.
- **Any other panic is said on the status line.** While the TUI holds the screen, a panic on another thread is recorded, shown as a refusal, and printed again after the screen is given back. With no screen up, as in the headless subcommands, the default hook prints it.

## Consequences

- A panic another thread catches on purpose, outside the planning worker, is still shown.
- A review rerun on an empty diff keeps the last review; one on a diff of only ignored files does not.

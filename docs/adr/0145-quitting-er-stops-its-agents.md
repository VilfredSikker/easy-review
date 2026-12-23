# Quitting er stops its agents, and leaves their runs as a crash would

_Area: agents-jobs._

_Amends ADR 0078._

Each agent leads its own process group, so it outlived the er that started it: it went on spending tokens and reading the checkout with nobody left to take its result, since the host is what commits a job's output (ADR 0112).

## Decision

- **Leaving er kills every running agent with its children, and refuses to start another.** `stop_all_for_quit` does both. The TUI calls it when `main` ends, a panic included; the desktop calls it on Tauri's `Exit` event, which also covers the relaunch after an update and macOS's own Quit.
- **A signal counts as quitting.** The TUI acts on SIGHUP (its terminal window closed) and SIGTERM; `er review`, `er setup` and the desktop act on SIGINT and SIGTERM. The agents are stopped first, then the signal takes its normal effect, so the exit status is unchanged. The headless commands leave SIGHUP alone, because catching it would undo `nohup`.
- **A quit is recorded as an interruption, never as the user's own stop.** The workflow record offers to finish an interrupted run and offers nothing after a cancel (ADR 0060). So a quit signals the processes without setting any caller's cancel flag, and a worker whose agent was just killed waits in the job runner until the process is gone instead of writing "failed" or "cancelled".

## Consequences

- `stop_all_for_quit` must be the last thing a process does. Work that waits for a job after it waits forever.
- SIGKILL and a power cut still leave agents behind; nothing in er runs then.
- On Windows the kill walks the child tree (ADR 0078), and no signal is caught.

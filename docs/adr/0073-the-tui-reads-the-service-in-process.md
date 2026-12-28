# The TUI reads the service in-process

_Area: front-ends._

## Context

Phase 5b moved the TUI off the App and onto the Workspace actors (ADR 0067).
The desktop reaches the actors through versioned resources over IPC (ADR
0072), and its tab list is the app registry that saves `tabs.json` and
`pr-open-cache.json` (ADR 0070). The TUI runs the service in its own process,
opens the tabs its command line names, and must redraw a frame without
waiting on anything.

## Decision

The TUI holds one `ServiceHost`
(`crates/er-service/src/host.rs`): an actor per workspace key, the settings
actor and one app registry, each started on first use.

- **The read path is in-process.** Each frame reads the active tab's
  published `TabContent` and draws its sections with the engine types they
  hold. A value phase 5 computes on the server (reviewed counts, thread
  ordering, the findings projection, job rows) comes from the same
  er-service builder the desktop's resources call, once per section
  revision, never once per frame. Nothing is serialized, and the TUI writes
  no rule a builder already holds.
- **The registry lives in memory.** It issues every key and lists every tab,
  so the actors refuse a load for a key it does not list, but it never reads
  or writes `tabs.json` or `pr-open-cache.json`. The TUI's tabs come from its
  arguments, and a TUI must never rewrite the tabs the desktop saved.
- **View state is the TUI's own.** `TuiView` holds, per tab key, the
  selection, cursor, scroll, panel, layers, filter, layout widths and text
  areas, and app wide the input mode and the overlay. Navigation runs on it
  through `er_engine::navigation`. `session.json` is its file: saved from the
  `TuiView` beside the tab's branch diff hash, restored only on the same hash.
- **Nothing on the loop waits on an actor.** Commands go out with `post`,
  replies are drained each tick, and an event from any actor or the registry
  asks for a redraw. Each second the loop asks every loaded tab to read its
  sidecars again, so a write made outside the process reaches the frame.

## Considered Options

- **Compute the derived values in er-tui from the sections.** Two front ends
  would hold one rule each, and drift between them is the defect the review
  rules rank highest.
- **Render the desktop's resources.** The TUI would decode a wire format it
  produced in the same process, for no reader outside it.
- **Share the desktop's saved registry.** The TUI would open the desktop's
  tabs, and the last of the two to save would overwrite the other's.

## Consequences

- er-engine has had no App and no `ui` feature since P77; er-engine's
  manifest test keeps the feature from coming back. er-tui's manifest test
  holds its er-engine lines to `default-features = false`, and the own-graph
  check (`cargo check -p er-tui --all-targets`) fails if a module relies on
  an engine feature that only another crate turns on.
- A source scan walks `crates/er-tui/src` and keeps every module from naming
  the App, from calling `send_and_wait` or `recv_timeout`, from writing or
  discovering settings itself, and from starting a thread. Four threads are
  allowed: the watched-file reader (`crates/er-tui/src/service/watched.rs`), which
  the scan holds to the service's watched-file reads
  (`crates/er-service/src/front_end/watched.rs`) and which reads the selected
  file's text with its snapshot diff, so a draw reads no file; the PR probe
  (`crates/er-tui/src/service/pr_probe.rs`), whose calls `github_tests` checks; and the
  background update check `main.rs` starts from `update.rs`, whose result the
  loop reads without waiting. The fourth builds the file watcher
  (`crates/er-tui/src/service/watcher.rs`), because installing a recursive
  watch walks the whole tree; see the amendment below. A test holds a load on a gated git port and
  bounds each key's frame.
- The lint gate's `er::front_end_deps` keeps the front ends' manifests to
  er-service and er-protocol among workspace crates, so a new engine call has
  to pass a reviewed service function.
- A write guard (`crates/er-tui/tests/writes.rs`) fails on a module that
  calls a write it names: the git and GitHub ports, er-github, er-store,
  er-engine's writers and `std::fs`. It exempts `crates/er-tui/src/service/session.rs`'s save,
  `update.rs`'s archive and binary, `crates/er-tui/src/service/shell.rs`'s first-launch notice
  (a one-time import of legacy projects) and `main.rs`'s `er uninstall`,
  which runs with no service. A git push whose result a match arm or a
  closure returns is out of its reach, since it reads the same as a list's
  push. A `use` that renames a name the guard holds is refused, so an alias
  cannot hide a write. The same walk fails on any path that says an area is
  not on this build, so no key, hub row or panel falls back to one.
- The TUI takes a few effects that are neither a sidecar, git nor GitHub
  write, nor a watched read, and the guards above allow each:
  - `os_launch::copy_to_clipboard` and the editor launch: an OS hand-off at
    the key press that touches no sidecar, git or GitHub state. An `$EDITOR`
    that is not a known windowed one runs in er's own terminal, so the loop
    leaves the alternate screen and raw mode and waits until it exits: two
    programs cannot share one keyboard. er catches Ctrl-C meanwhile, since
    the terminal sends it to both.
  - `os_launch::open_pr`: `gh pr view --web` through the GitHub port, on a
    thread er-service starts, so the key never waits on starting `gh`. The
    key notifies at once, and a failed start shows no error.
  - `dir_browse::read_directory`: a local listing for the open picker.
    Only the rows it lists and their `.git` probes are capped; the
    directory itself is still read in full on the key press.
  - `copy_text::review_json` and `questions_json`: copy the stored bytes and
    write nothing.
  - `init_cli_path`, `store_audit` and the start-up port reads
    (`startup::plan`'s git and `gh` reads): process start-up, before
    the loop runs. After that the TUI holds the git and GitHub ports alone,
    for the watched reader, the PR probe and the browser open, and calls no
    `ServiceHost::ports()`.
- The TUI and the desktop each run a settings actor over one `config.toml`,
  as the two processes did before; ADR 0005's rule against a reload that
  overwrites live config still holds.

## The watcher thread, the cached Log panel and the watched-file worker (2026-12-27)


- **The file watcher is built off the loop, and a refresh waits until it is armed.** A recursive watch walks every tree it covers when it is installed (ADR 0217 leaves top-level ignored trees out), and the TUI installs one on every switch to a tab with another root. A thread builds the watcher and the tick collects it. A failure turns watching off and is shown as a watch error, from a tab switch as from the watch key. The refresh queued for a tab shown again waits until that tab's watcher is armed: sent earlier, a change made between the refresh and the watch would be missed. Each watcher reports on its own channel, so one abandoned while still walking cannot report a change for the tab shown after it, though its walk still runs to the end. The watch indicator shows while the watcher is still arming.
- **The Log panel is cached, and read once more after it moves.** While a command runs the panel redraws every tick, and copying the whole bucket log for each frame is wasted work. The TUI keeps the log it last copied, stamped with the task rows and their written-line counts, and copies it again only when the stamp moves, then once more on the next frame although the stamp has not moved. The task host bumps the count and releases its tasks lock before it adds the line to the bucket log, so a frame drawn between the two sees the new count and the old log. The second read looks redundant and is not: without it the last line of a command that then goes quiet may never show. Adding the line under the tasks lock in the service would remove the need for it.
- **Watched files are read on one worker, in order, with one scan in flight.** A scan of a large repository can take longer than the rescan interval, and a read sent before a delete could otherwise land after it. A scan's generation rises only when the tab or the settings move or the list is cleared, and a landed scan of an older generation is dropped, so a cleared list is not filled again. The periodic rescan and the rescan after a write keep the generation, and wait while a scan of it is still out, so a slow repository rescans as fast as it can answer and no faster. A path whose delete was sent is remembered while the listing still shows the file, so no first snapshot is saved for a file that is going away; a refused delete names no path, so all of them are forgotten. A worker that dies is said once on the status line and is not restarted.

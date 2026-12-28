# Dev tooling works around its hosts

_Area: tooling._

The development loops run on hosts that misbehave in specific ways: a Tauri
webview that drops style updates, ports held by stale servers, worktrees that
share `node_modules`, and cloud containers on overlayfs. Each workaround below
looks removable and is not.

## Choices that would surprise a reader

- **`scripts/tauri-dev.sh` picks a free dev-server port, starting at 5183.** A
  stale server on 5183 would otherwise block the launch. The chosen port goes
  to both Vite (`VITE_DEV_PORT`) and Tauri's `devUrl`, so the webview loads the
  server that was started.
- **Vite keeps `strictPort` on.** If Vite drifted to another port on its own,
  Tauri's `devUrl` would point at the wrong server.
- **Vite's `fs.allow` includes the real path of `node_modules`.** Worktrees can
  share dependencies through a `node_modules` symlink that resolves outside the
  workspace root.
- **A CSS change forces a full page reload instead of hot replacement.**
  Tailwind v4 in the Tauri webview occasionally drops a CSS hot update
  silently; a slightly slower refresh buys styles that are always current. Only
  `.css` files trigger it; Svelte components still hot-reload.
- **`scripts/cloud-agent-install.sh` runs `rustup update` only when stable is
  older than `MIN_RUST_VERSION`.** An unconditional update fails on overlayfs
  when `RUSTUP_HOME` is `/usr/local/rustup` (EXDEV on rename).
- **`just mutants` records a run date only for a completed default run.** Mutation testing stays (ADR 0104), and `just mutants-stale` reads the date the recipe stamps in `quality/mutants-last-run.txt` to say how old the baseline is. Only the default run, over er-core and er-store, stamps it, since a run over other crates is not the baseline the stamp describes. Exit 0 (every mutant caught) and exit 2 (mutants survived) count as completed; survivors are the usual result and the reason a baseline exists, so exit 2 must not read as a failure. Any other status means the run did not finish, and stamping it would claim a baseline that was never produced. The recipe runs cargo-mutants as an `if` condition to capture its status, because the justfile's shell is `bash -eu`, which would exit before a later `rc=$?` could read it, and an `if` condition is exempt from `set -e`. The recipe still exits with cargo-mutants' own status, so a run with survivors reports failure to its caller after it records the date.

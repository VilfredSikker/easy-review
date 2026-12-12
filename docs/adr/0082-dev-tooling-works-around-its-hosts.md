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

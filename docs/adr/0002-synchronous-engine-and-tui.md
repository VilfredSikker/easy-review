# The engine and TUI are synchronous; tokio lives only in the front ends that need it

_Area: service-state._

The shared crates (`er-core`, the adapters and `er-service`) have no async items and no runtime handle, and `er-tui` drives everything from a blocking loop — crossterm `poll` every 50ms plus `std::sync::mpsc` channels for file-watch events. Only `er-desktop` (Tauri commands) and `er-mcp` (MCP stdio server) depend on tokio, and each declares it for itself.

The trade-off was deliberate: the core's work is shelling out to git, parsing, and rendering, none of which an async runtime helps with, so tokio in the shared crates would be weight every consumer pays for and nobody uses. The front ends that genuinely need concurrency declare it at their own layer rather than imposing it on the core.

## Consequences

- Heavy Tauri commands are `async fn`s that wrap a blocking body in `run_blocking` (`tauri::async_runtime::spawn_blocking`), so the front end's concurrency and the service's blocking calls meet at that boundary and nowhere else.
- The TUI runs one threaded `ServiceHost` (ADR 0073): the workspace actors,
  the settings actor and the run worker are plain threads, and the loop
  drains their replies each tick and never waits on one. The TUI process is
  threaded but has no runtime, and er-service, which both front ends share,
  has no tokio either.
- Neither the TUI nor a headless consumer can `await` a service call; a change that wants `await` inside a shared crate is a signal the work belongs in a front end instead.

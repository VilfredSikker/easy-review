# Agent concurrency is a queue plus a process-wide slot pool

_Area: agents-jobs._

_Amended by ADR 0074: the task host that queues agent runs lives in er-service._

Review, expert, professor, triage and diagram spawns enter a FIFO queue in er-service's task host (`TaskHost`, ADR 0074), bounded by `ai_hub.max_concurrent_reviews` (default 3, meaning an unset or zero value; the TUI picker offers 1–6 and the desktop apply path accepts 1–16), and `er_agent::agent_slots` is a process-wide counting semaphore acquired before the spawn so that simultaneous arena runs cannot multiply the process count. A burst of review actions has to queue — with no bound, each click forks another provider process. Queued tasks render as a cancellable "queued" pill; the host starts them, oldest first, as slots free.

Coverage follows acquisition. Every path that spawns a review agent acquires a slot, so the cap holds for the work it is meant to bound. It is not a claim about subprocesses in general: a path that spawns something other than a review agent takes no slot.

The pool is private to `er-agent` (P33b). `JobRunner` takes the slot for each attempt and releases it when that attempt ends, so the acquisition and the spawn cannot drift apart; the engine no longer holds a slot itself. The acquire functions are not reachable from another crate, and the `er::agent_spawn` gate reports a raw `Command::new` outside `er-agent` and the OS-launch modules.

## Consequences

- The bound is a property of the runner, not of each call site. A spawn added through `JobRunner` inherits the cap; one that bypasses the runner is a gate finding, not an uncapped path.
- A retry holds one slot per attempt, never two: the attempt's guard drops before the backoff, and the next attempt acquires again.

## Choices that would surprise a reader

- **The MCP review kit and upload path take no slot.** `crates/er-service/src/agent_jobs/sidecar_upload.rs` spawns no agent CLI: the client agent writes the artifacts and the path only validates and stores them, so it never competes for `agent_slots`.
- `provider::spawn` and `provider::run` take no slot; the caller decides whether a run is charged to the pool. `JobRunner` is the slot-holding caller, and model discovery deliberately is not.
- The pool has two caps, background reviews and arena rounds, plus a shared ceiling. One shared pool let a long review and a short arena round starve each other; separate caps let both progress while the ceiling still bounds the total. All three counters sit under one `Mutex` + `Condvar`, so an acquisition that needs two conditions takes both in one step with no lock ordering to deadlock on, and it works from plain OS threads without an async runtime. Waiters re-check their cancel flag every 200ms so a cancelled run stops waiting promptly.
- Each `JobRunner` retry attempt runs on a fresh run handle bridged to the caller's cancel flag, so an earlier attempt's watchdog cannot fire into the next and each attempt has its own deadline. The verdict checks timeout before cancel, because a deadline kill also sets the cancel flag and would otherwise be reported as a user stop.
- When `run_until_result` gets its reply early, the slot, the rest of stdout and the stderr drain move to a reaper thread. A CLI that answered but has not exited still counts against the cap, and dropping the pipe would kill it on its next write.
- **`er::agent_spawn` has no allow list.** A spawn outside `er-agent` fails unless it is in a reviewed OS-launch file, which is a hand-off to the OS (clipboard, editor, file manager, `tar`). Every `agent-spawn-os-launch` entry must be `crates/<crate>/src/os_launch.rs`, at most one per crate. That list is permanent, so an entry with no findings is not stale; the path shape is what keeps the carve-out small. A literal `git` or `gh` spawn is left to the git and gh rules.
- **The test-support exemption is an exact path, and its premise is checked.** `crates/er-engine/src/test_support.rs` is exempt by path, so a normal module cannot borrow the exemption by name. That is only safe while the module compiles solely under `test` or the `test-support` feature, so the gate fails when `crates/er-engine/src/lib.rs` declares `mod test_support` without that gate.
- **The spawn visitor skips a matching callee but walks every other one.** Walking a matched `Command::new` path again would report the call twice. Skipping all callees would miss a spawn inside an immediately invoked closure, whose body sits in the callee position.
- **The `Command` alias collector reruns until the alias set stops growing.** Type aliases can point at each other in any order, so one pass can miss a chain.

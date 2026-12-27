# Threads that can reach the storage root stay unnamed

_Area: tooling._

## Context

A test that drives the service sets one storage root for the whole process with `er_store::root::with_process_test_storage_root`. Under `cargo test` several tests share a process (ADR 0146 keeps that working), and libtest runs each test on a thread named after it. So the store lends the process root only to unnamed threads: the threads a test's own code spawned get it, and another test's thread does not. A named thread sees only a root set on that thread or in `ER_STORAGE_ROOT`. Without one it resolves the real root, and in a test build that is a panic ("test resolved the real storage root").

## Decision

Every thread that can read or write a store is spawned unnamed. That covers the flow advance thread, each flow stage worker, the planning worker, the task host's runner and line reader, the actor's effect and fetch threads, the job effect thread, the settings effect thread, the registry, sidecar-reload and worktree threads, and the desktop's publish tick. They use `std::thread::Builder::new().spawn(..)` with no `.name(..)`: it returns an error rather than panicking when a thread cannot start. A name is not missing by mistake.

A thread that does no store work of its own may be named. The workspace and settings actors are named because their store work runs on the unnamed effect threads they spawn; the desktop's relay, PTY and watcher threads are named too. A named thread that starts to reach a store has to take its root explicitly on that thread.

## Consequences

- Naming one of these threads for a debugger or a panic message breaks every test that drives it under a process root, and the failure shows up as a panic about the real storage root, far from the name.
- The job tests also read the thread name: they tell the job effect thread from the named workspace actor thread by its having none (`a_job_never_spawns_on_the_actor_thread`). Naming the effect thread breaks that test as well.
- Under nextest each test has its own process, so the guard does nothing there. It matters for `cargo test`, which ADR 0146 keeps running.
- Each spawn a reader would want to name carries a pointer to this ADR.

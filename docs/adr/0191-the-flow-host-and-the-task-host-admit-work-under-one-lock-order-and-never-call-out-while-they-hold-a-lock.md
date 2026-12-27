# The flow host and the task host admit work under one lock order, and never call out while they hold a lock

_Area: agents-jobs._

## Context

Two hosts in one process write into review buckets. The flow host runs a review flow's stages and owns the bucket through a lease (ADR 0044, ADR 0060). The task host runs every other agent task (ADR 0074). Each has its own lock and its own admission check. A flow may start only when nothing else writes into the bucket, and a task may start only when no flow holds it. If the checks run in the wrong order, both can pass at once. Two clicks can also arrive together, and each host tells watchers and the person when a row moves. Every one of these is a race when it is checked in two steps, and every call out is a deadlock when it runs under a host's lock.

## Decision

**One lock order.** The flow host's lock comes first, then the bucket lease, then the task host's lock. Code that holds the task host's lock never takes the flow host's.

**A flow checks for producers only once it holds the lease.** It probes admission, takes the lease, and only then reads the bucket's producers: its own running stages and the task host's writers. A task queued from then on is refused by the task host's own admission, because the lease is now visible, so none can slip in between the check and the lease. A standalone arena run probes admission the same way and then holds a lease until its last run drains, so a flow that owns the bucket refuses the start rather than making it wait.

**The task host admits under one lock.** Queueing a task and holding a tab command each take the tasks lock, probe the bucket's admission, check for the same kind on the same target (and, for a held command, for another task editing the same checkout) and push the row before letting go. Two clicks queue one task, and a flow that takes the bucket either sees the task or makes this probe refuse it. The admission probe never waits for the lease, so holding the tasks lock across it cannot deadlock with a flow.

**A tour is the one task that runs beside a flow.** It reads its own prepared diff and writes only `tour.json`, which no stage of a review flow reads or writes. So it skips admission and does not count as a producer of its bucket.

**Nothing is called out under a lock.**
- The task clock is bumped after the tasks lock is released, so a watcher never runs under it. A watcher that answers `false` is dropped.
- The flow host watches the task host. A flow whose release was held back by a host task has no stage left to tick it, so the task host's change wakes the actor, which advances the flows and lets the lease go.
- A held tab command's launcher is called under the tasks lock, so it may only spawn. Its runner waits for an agent slot on its own thread.

**A task is fixed when it is asked for, and fails at once or not at all.** A queued task carries its own config and AI pick, so a later change of either cannot retarget it. Its job is prepared on the calling thread before the worker starts, so a refused launch is reported to the caller. A stage still waiting for its slot is cancelled before it launches and never runs; a launched stage is left to drain.

**Notices follow the order of events.**
- The started notice goes out before the job runs, so a quick failure is told after the start, never before it. Validation says "Validation started" before it launches its agents for the same reason.
- A caller that starts several tasks at once tells the person once: a scoped run launches its reviewers quietly and reports the run as a whole. The host sends no started or queued notice for a quiet task. If a quiet task has to wait, the host clears its quiet flag under the same lock that found it waiting, so a dispatch cannot start it between the two, and its later start from the queue is told like any other.

**A lock a driver panic poisoned is still read.** Refusing a poisoned flows lock would strand every lease the flows hold until the process exits. An advance that cannot get a thread clears its pending flag, so a later request still runs.

## Consequences

- A new path that takes the task host's lock and then reaches into the flows deadlocks against a flow start. It has to release the task host first.
- Moving the producer check before the lease reopens the race. The order is the fix, not a style.
- A new path that checks "is this busy" and pushes in separate lock scopes reopens the double-queue race.
- A new call to a hook, a watcher or the slot pool from inside either lock risks a deadlock. It belongs after the lock is dropped.
- A new task kind that writes only a file no flow stage touches may join the tour's exception, but only by the same argument.

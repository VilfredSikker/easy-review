# Work that waits on the actor, a port or a process runs off the actor thread

_Area: service-state._

## Context

Each workspace has one actor thread. Effects run off it through `WorkspaceDeps` (ADR 0067), and a front end's key never waits on it (ADR 0073). Agent jobs, annotation writes and PR actions all reach git, `gh` or a child process, and the agent job sink answers its submitter through the actor itself. A call made on the wrong thread either stalls every tab of the workspace or never returns. These are the places where the right thread is not obvious from the call.

## Decision

- **A job submit asserts it is off the actor.** The submitter waits on its ticket, and the actor is what answers it, so a submit made on the actor thread would wait forever. The guard panics instead, and the job effect itself checks again when it starts.
- **Cancelling a job hands back the kill, and the actor runs it as an effect.** The kill signals the process group, which is subprocess work like any other.
- **Arena progress wakes the actor once per publish.** Progress ticks arrive in bursts, and the actor reads every run's latest state when it publishes, so a pending flag folds the wake-ups into one. The flag is cleared before the read, so a tick that lands during the read raises another wake-up instead of being lost.
- **Annotation writes and PR actions fetch through the ports on an effect thread.** The diff an annotation write needs and the `gh` call a PR action makes both go through the ports. The port guard panics a port call made on the actor thread, and the caller would see that as the actor disconnecting, not as an error it could report.

## Consequences

- A new command that calls a port, kills a process or submits a job has to run as an effect. The guards make the mistake fail loudly in tests rather than hang in use.
- The arena section of a published view can trail the latest tick by one publish. It is never left stale, because the cleared flag lets the next tick wake the actor again.

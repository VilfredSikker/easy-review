# gh and network git calls are time-bounded and cannot prompt

_Area: git-github._

`Command::output()` has no upper bound. A black-holed TCP connect, an unresponsive GitHub, or an ssh passphrase prompt read from `/dev/tty` leaves the caller blocked until the OS or a person gives up, and a caller that holds a lock while it waits freezes everything behind that lock instead of degrading one row. So every `gh` call, and every `git` call that can wait on the network, runs through `crates/er-git/src/proc.rs`, which kills the child once a timeout elapses and sets the environment switches that stop a tool from asking a question. A timeout returns `TimedOut`, so a slow call is told apart from a failed one and the callers' fallback branches become reachable.

## Choices that would surprise a reader

- `GH_TIMEOUT` is 10s. A warm `gh repo view` measures about half a second, so ten seconds is far past any healthy response while still short enough that a stall surfaces as an error instead of a frozen window. The open-PR listing for stack walking keeps that bound too: a worker stuck on a stalled `gh` is worse than a timeout the caller can retry.
- `GIT_FETCH_TIMEOUT` is 30s, longer because a large ref legitimately takes longer to transfer; it matches the desktop HTTP client's read timeout.
- `GIT_PUSH_TIMEOUT` is ten minutes. A push runs the repository's pre-push hook, which often runs a test suite, so the network bound would make such a repository impossible to push from.
- A push runs in its own process group, and its timeout kills the group. Killing git alone leaves the hook running, and each retry would start another copy beside it. It signals through the `kill` binary for the reason ADR 0078 gives.
- A push sets `SSH_ASKPASS_REQUIRE=force` unless the user set it. A background process group that reads `/dev/tty` is stopped by the terminal, so an ssh passphrase prompt would hold the push for its whole limit; asking through the askpass program, or failing without one, ends it at once.
- stdin is null, except where the call feeds the child its input from a thread of its own, and `GH_PROMPT_DISABLED`, `GH_NO_UPDATE_NOTIFIER` and `GIT_TERMINAL_PROMPT=0` are always set, because a tool that reads `/dev/tty` directly is not stopped by closing stdin. Each tool ignores the other's variables, so one helper sets all of them.
- `GIT_SSH_COMMAND` is deliberately not set. Forcing `BatchMode` there would override a user's own `core.sshCommand` or `GIT_SSH` and break a working setup that needs a specific identity or proxy. The kill timeout still unblocks the caller; a prompt in an ssh child may linger.
- stdout and stderr are drained on their own threads from the moment of spawn. Draining after exit deadlocks: a child whose output exceeds the pipe buffer blocks in `write` and never exits, so a healthy large command (`gh pr diff` on a big PR) would always time out.
- On timeout the reader threads are not joined. A grandchild that outlived the kill can hold the pipe open, and joining would bring back the unbounded wait; the readers end with the pipe on their own.
- `gh stack view` runs with `--json` and the prompt switches, since without them it opens an interactive TUI under a TTY and would block the worker thread that runs it.
- A detached `gh` that hands a URL to the browser outlives its caller, so it is reaped on its own thread: the caller must not block on the launch, and the child must not linger as a zombie until the app exits.

## A bounded call returns shortly after its child exits, and a diff in a partial clone has its own bound (2026-12-27)

Added with the quality pass (2026-12-27).

- **The readers are not joined after a normal exit either.** A reader returns only when every write end of its pipe is closed, and a descendant that inherited the pipes, such as a tool a pre-push hook starts in the background or an ssh ControlPersist master, holds them open after git exits. Joining the readers then blocked the caller of a finished push for as long as that descendant lived. The readers now hand their output over in chunks; once the child exits, the caller keeps collecting for a fixed half second and returns what has arrived. With no such descendant the pipes close with the child and the call returns at once, and what git itself wrote is already in the pipe by then.
- **The grace is fixed, not the time left in the timeout.** Waiting out the rest of a ten-minute push limit for a background hook process would bring the unbounded wait back in another form.
- **A diff between two revisions runs under its own two-minute bound, in its own process group.** The large-PR fallback clones with `--filter=blob:none` and diffs two commits in that clone, so the diff itself downloads every changed blob from the remote; it used to run with no bound at all. That can take longer than the 30s bound for an ordinary fetch, and killing the group also ends the fetch git started for the missing blobs.
- **Consequences.** Output a descendant writes after the child exits, past the grace, is lost; it was never the command's own. A reader left behind stays blocked, holding a thread and a file descriptor, until the descendant that holds the other end exits, and the caller does not wait for it. A pull request whose changed blobs take longer than two minutes to download fails its clone fallback with a timeout instead of hanging the worker.

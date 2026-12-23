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

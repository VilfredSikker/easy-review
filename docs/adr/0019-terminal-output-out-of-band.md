# Terminal output streams over events, not the snapshot

_Area: desktop-protocol._

_Amended by ADR 0072: the desktop has no snapshot and no `poll`; it reads versioned resources._

Terminal sessions are not snapshot state and do not bump the desktop revision; their output reaches the frontend only through terminal events (`terminal-output`, closed by `terminal-exit`). Output arrives at byte rate, so routing it through the poll-and-revision contract would either flood the wire with rebuilt snapshots or drop output between polls. A PTY is also an OS resource that has to be killed and reaped, which does not belong in a state model that is rebuilt and diffed on every poll.

## Consequences

- A terminal's contents cannot be restored from a snapshot. Whatever the frontend did not buffer from the event stream is gone on reload.
- The backend stops reading a PTY while too many bytes it sent are still undrawn. The page acknowledges bytes once xterm has drawn them, so a program that prints without pause slows down and the window stays usable.
- A shell no terminal shows keeps running, and its output is read and dropped. Pausing it would stop a dev server the moment its reader switched tabs, and holding its output would grow without limit.
- A session belongs to a tab by its key (ADR 0068), never by its position, and ends when the key leaves the tab list. Opening something else in place gives the tab a new key, so that ends the shell too.
- The backend picks a new shell's folder from the tab's key, by the rule a load uses to find a branch's checkout. The page learns that checkout only once the diff and the worktree list have arrived, so a folder named by the page could be the main checkout. A pull request's tab carries no branch name, so its head branch comes from the pull request list held in memory. When the list lacks it, the branch is checked out nowhere, or its worktree was deleted by hand, the shell opens in the tab's repository.
- A shell that already runs stays in the folder it started in, since ending it would end what runs in it. The drawer names the shell's own folder, and says so when the branch is now checked out elsewhere. A branch checked out nowhere has no such folder to name, so the drawer says nothing then.
- A shell whose folder is gone is refused with that folder's name, since the PTY library would start it in the home folder without saying so. A pull request with no local repository names no folder, and its shell does start in the home folder.
- Terminal activity never triggers a revision, so a poll-based refresh will not pick it up. Code that waits on the revision event to observe a terminal session is waiting on the wrong signal.

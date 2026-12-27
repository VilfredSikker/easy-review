# Watched files are resolved by git, stay inside the repo and are snapshotted atomically

_Area: git-github._

A watched file is one git ignores that the reviewer asked to see anyway, diffed against a saved baseline. That makes three things matter: which files a pattern names, whether git really ignores them, that no read or delete reaches outside the repository (`crates/er-git/src/status.rs`), and that the baseline is never half-written. The baseline lives in managed storage, in a `snapshots` directory beside the tab's sidecars, and er-store writes it (`crates/er-store/src/snapshot.rs`).

## Choices that would surprise a reader

- Watched-file patterns ending in `/**` or `/*` are rewritten to `/**/*`. The glob crate's `**` alone yields directories, and a user who writes `dir/*` means every file under it.
- Which paths git ignores is answered by one batched `git check-ignore -z --stdin` call, not one subprocess per path, which cost about 15ms per watched file on every tab open. `-z` also disables `core.quotePath`, so non-ASCII paths echo back verbatim and match their inputs.
- The input goes to `check-ignore` on a writer thread of the bounded subprocess runner (ADR 0093), so a long list cannot block against unread output; closing stdin is the end-of-input signal.
- A baseline snapshot is copied to a temporary and renamed into place, so a crash mid-copy cannot leave a truncated baseline that later shows a misleading diff. The temporary carries the pid and a counter, so two saves of one file never share it.
- Reading, snapshotting and deleting a watched file check that the path is still inside the repository after links are resolved, so a symlinked directory cannot carry any of them outside it.

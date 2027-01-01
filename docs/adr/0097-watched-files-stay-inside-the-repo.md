# Watched files are resolved by git, stay inside the repo and are snapshotted atomically

_Area: git-github._

_Amended by ADR 0217: a snapshot copies at most 4 MiB._

A watched file is one git ignores that the reviewer asked to see anyway, diffed against a saved baseline. That makes three things matter: which files a pattern names, whether git really ignores them, that no read or delete reaches outside the repository (`crates/er-git/src/status.rs`), and that the baseline is never half-written. The baseline lives in managed storage, in a `snapshots` directory beside the tab's sidecars, and er-store writes it (`crates/er-store/src/snapshot.rs`).

## Choices that would surprise a reader

- Watched-file patterns ending in `/**` or `/*` are rewritten to `/**/*`. The glob crate's `**` alone yields directories, and a user who writes `dir/*` means every file under it.
- Which paths git ignores is answered by one batched `git check-ignore -z --stdin` call, not one subprocess per path, which cost about 15ms per watched file on every tab open. `-z` also disables `core.quotePath`, so non-ASCII paths echo back verbatim and match their inputs.
- The input goes to `check-ignore` on a writer thread of the bounded subprocess runner (ADR 0093), so a long list cannot block against unread output; closing stdin is the end-of-input signal.
- A baseline snapshot is copied to a temporary and renamed into place, so a crash mid-copy cannot leave a truncated baseline that later shows a misleading diff. The temporary carries the pid and a counter, so two saves of one file never share it.
- Reading, snapshotting and deleting a watched file check that the path is still inside the repository after links are resolved, so a symlinked directory cannot carry any of them outside it.

## Snapshots are plain copies, taken only from a regular file (2026-12-27)

Added with the quality pass (2026-12-27).

The baseline is a byte-for-byte copy of a file the reviewer chose. It has no envelope and no version, and nothing parses it, so it fits none of the stored kinds; it still lands below a managed directory. The watched patterns are the reviewer's, but the files they match are whatever the checkout holds, and a cloned repository can track a link that points anywhere.

- **A snapshot is not a registered kind.** The scope audit ignores `snapshots/**`, so a baseline is never reported as an unknown artifact.
- **er-store writes the snapshot, and er-git only reads it.** The diff runs `git diff --no-index` against the saved copy and writes nothing; with no saved copy yet it answers "no snapshot" rather than making one. Disk writes stay behind er-store's API (ADR 0098).
- **The save takes a source path and copies from it, never bytes.** A public er-store function that took a buffer beside a store selector would trip `er::store_bytes` (ADR 0062). Copying from a path keeps that rule whole and never holds the file in memory.
- **The file itself must be a regular file, not a link.** The containment check above resolves the parent through links; the file at the end is then read without following it. A link in the checkout would otherwise put the content of a file outside the repository, such as a key or a credentials file, in the view and a copy of it in managed storage. The read and the save now refuse it, as delete and the inline fix already did.
- **er-store and er-git keep twin path checks.** Both refuse an absolute path or `..`, both resolve the parent inside the root, both require a regular file, and both give the same messages, so a refused path reads the same whichever side refused it. er-store cannot depend on er-git, so each crate keeps its own copy, and a change to one is made to the other in the same pull request.
- **The content read for display is capped at 4 MiB,** the same size as the untracked-file read; a larger file is refused with its size rather than loaded whole.

A reviewer who watches a file that is a link sees an error for it instead of its content and cannot snapshot it. Discovery applies the same check, so the listing leaves out a file the read and the save would refuse.

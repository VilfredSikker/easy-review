# Git's text output is read the way git actually prints it

_Area: git-github._

`er` shells out to git (ADR 0001), so its model of a commit, a blame or a base branch is only as good as its reading of git's text. Several of git's formats have quirks a straightforward parser gets wrong: fields that appear only once per commit, blank lines and missing sections, a `.git` that is sometimes a file. Each reader below follows what git prints, and asks git narrowly rather than enumerating (`crates/er-git/src/blame.rs`, `crates/er-git/src/status.rs`).

## Choices that would surprise a reader

- Every patch is asked for with fixed `a/` and `b/` prefixes and `core.quotePath=false`, because a user's `diff.noprefix` or `diff.mnemonicPrefix` otherwise changes the line a file's path is read from. Names are still unquoted when parsed: git always quotes a name holding a quote, a backslash or a control character, and the diff `gh` returns is made with settings `er` does not choose.
- A hunk ends where its own header counts say it does. A deleted line starting `-- ` prints as `--- `, the same as a file header, and only the counts tell the two apart.
- An untracked file over a few megabytes is listed with its size and modification time and its content is left unread. Every refresh would otherwise copy the whole file, and the two values still move the file's hash when it is edited.
- Blame for a commit range attributes added lines from `git blame <start>..<end>`; lines whose blame stops at the boundary existed before the range and stay unattributed. Deleted lines come from `git blame --reverse`, which names the last commit a line still existed in, and the commit that removed it is that commit's first-parent successor. That successor is exact on linear history and a best guess across merges, so deleted-line attribution is best-effort and its failure never fails the added side.
- Blame without a range start runs with `--root`; without it git reports a root commit as a boundary and its lines would go unattributed.
- Porcelain blame repeats the `<sha> <orig> <final>` header before every line but names `boundary` only the first time a commit appears, so the boundary flag is applied after the whole output is read.
- `git log` metadata is delimited with `\x1e`, so a commit's fields sit on one line whatever its subject contains. The reader skips the blank line git puts before `--shortstat` and accepts a missing stat, which git omits for empty commits and merges.
- A commit diff is asked for by the full hash, never the short one: an ambiguous short prefix makes git fail.
- Base-branch detection uses targeted `rev-parse` probes, not `for-each-ref`. Enumerating every local and remote-tracking ref costs more on a large repository than the few names the chain asks about, and `for-each-ref` does not populate `%(HEAD)`, so the current-branch exclusion would have to come from elsewhere anyway.
- A merge in progress is found through `git rev-parse --git-dir`, not `<root>/.git`: in a linked worktree `.git` is a file.
- A worktree carries the `HEAD <oid>` from `git worktree list --porcelain`, so a cache of worktree metadata keys on a change signal instead of a timer: a commit, a rebase and a branch switch all move it.
- In an scp-like remote (`[user@]host:path`), a slash before the colon or a one-letter drive prefix (`C:/…`, `C:\…`) means a filesystem path, not a host.

## Untracked files are shown the way git would add them, within a read budget per refresh (2026-12-27)

Added with the quality pass (2026-12-27).

Git's own diff leaves untracked files out, so the unstaged view and the checkout-against-base view append a synthetic new-file patch for each file `git ls-files --others --exclude-standard` lists (`crates/er-git/src/status.rs`). That text is what the reviewer sees and what review agents are sent, so it says what `git add` would record and nothing else. It is built on every live refresh, so it also has to stay cheap.

- **A link is shown as git records one:** mode `120000` and one added line holding the link's target, with no newline at the end. Its target is never read. Following the link would show the content of whatever it points at, which can be a file outside the repository, as if it were the new file.
- **A binary file is shown as git prints a binary add.** A file with a NUL byte in its first `BINARY_SNIFF_BYTES`, or one that is not valid UTF-8, gets `Binary files /dev/null and b/<path> differ` under the new-file header. Leaving it out made an added image or binary invisible.
- **One refresh reads within a budget.** Besides the per-file limit (`UNTRACKED_READ_LIMIT`, the "few megabytes" above), a refresh reads at most `UNTRACKED_READ_FILES` files and `UNTRACKED_READ_TOTAL` bytes in all. Past either, each remaining file is listed with its size and modification time and left unread, like a file over the per-file limit, so an un-ignored build or vendor tree costs a stat per file instead of gigabytes of reads. Its hash still moves when it changes, because the size and time are in the text.
- **The budget is charged from the stat, and the read stops one byte past it.** A file that grew between the stat and the read is listed unread too, so no cap can be passed by a file that is still being written. Which files the budget reaches follows git's listing order.
- **A diff that exits non-zero is an error whatever its stderr holds.** When stderr is empty the message falls back to the exit status. A git killed by a signal exits with nothing on stderr, and reading its empty or partial output as the answer showed "no changes" (ADR 0077).

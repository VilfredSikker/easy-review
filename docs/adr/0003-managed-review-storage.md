# Review artifacts live in managed app data, not in the repo

_Area: storage._

Review sidecars (triage, review.json, questions/notes, github-comments, reviewed.json, checklist, tour) are written under `<storage_root>/repos/<repo>/branches/<branch>/view-buckets/<bucket>/`, one bucket per view, with the PR bucket kept separate at `<storage_root>/repos/<owner_repo>/prs/pr-<N>/`. Repo folders are `<slugified, lowercased owner-repo, at most 80 bytes>-<8 hex of SHA-256(owner/repo)>`, and branch folders carry the same kind of hash, so two branches whose names slugify alike stay in separate folders. A clone with no `origin` hashes its canonical path instead, with the directory name as the readable part. `ER_STORAGE_ROOT` is the root as given; otherwise `storage_root()` is `<base>/v1`, where `<base>` is the platform app-data directory plus `easy-review`. The TUI and the desktop app resolve the same path for the same branch; two front ends that resolve it differently would each review state the other never wrote, while both looked as though they were working. On Unix the root is made and kept at mode 0700, which closes every note, diff and prompt under it to other accounts on the machine; the files below keep the umask's modes. A sticky directory given as `ER_STORAGE_ROOT`, such as `/tmp`, is left as it is. Keeping artifacts out of the tree also means no `.gitignore` entry and no diff noise in the repo under review.

## The `v1` segment

Data written before 1.0.0 sits directly under `<base>`. It is left where it is and never read: a pre-1.0 `config.toml` has keys this version deletes, and reading it in place would greet every upgrading user with an error. The first launch that finds entries other than `v1/` under `<base>` shows one notice naming `<base>` and its old `config.toml`, then writes `<root>/.legacy-root-noticed`. Either front end writes the same marker, so the notice appears once per machine. `er uninstall` targets `<base>`, not `v1/`, so both the old data and the current data go. With `--keep-config` it targets what lies in `<base>` and `v1/` around `config.toml`, `agents.toml` and their backups, because the live settings sit among the data it removes.

## Consequences

A new sidecar must resolve its directory through `crates/er-store/src/layout.rs`; a hand-built path is how the two front ends drift apart.

## Choices that would surprise a reader

- **`install.sh --uninstall` mirrors `er uninstall` when `er` is not on the PATH.** It collects the same categories as `crates/er-service/src/uninstall.rs` and resolves XDG roots the way the `dirs` crate does, taking one only when it is absolute: a relative root would put the removal paths under whatever directory the script runs from. Like `er uninstall`, it always removes the legacy `~/.cache/er` and the npm launcher's cache root (`easy-review/er-mcp/<tag>`), even with `--keep-data`.
- **`er uninstall` removes what it is running from only after it has exited.** The running binary or `.app` bundle is left out of the immediate removal and handed to a detached waiter (`sh` on unix, PowerShell on Windows), and the front end then quits, also when another removal failed, because a process that stayed open would leave them behind. The waiter watches the process for about 60 seconds. It compares the process start time as well as the PID, so a PID the system hands to another process does not keep it waiting. When the time runs out and the same process is still there, it deletes nothing: a blind `rm -rf` could remove files a running program still uses, and leaving them is the safe failure.
- **Removal never follows a symlink, and takes only absolute cache roots.** A link is unlinked and its target left alone, a dangling link still counts as present, and a relative `XDG_CACHE_HOME` is ignored.

# er Map runs as the embedded tool at a commit, on node or bun, outside the agent pool

_Area: agents-jobs._

Repo Home's Architecture tab shows the er Map of a repository. The map comes from `tools/er-arch-map/er-arch-extract.mjs`, which is Node code with no dependencies. The app runs that script itself rather than a Rust port of it, and keeps its output as a regenerable cache. The runner lives in `crates/er-service/src/arch.rs`, the hardened spawn in `crates/er-agent/src/script_run.rs`, and the cache rules in `er_core::arch_map`.

## Decision

- **The script is embedded and run as it is.** The binary carries the script (`include_str!`) and writes it to managed storage under a folder named for its sha, so the code that runs is the code the app was built with, whatever the checkout holds. The map's extractor sha is the first ten hex digits of the same hash, so a cached run is matched to the script that made it.
- **Node 18 or later first, then Bun, from PATH.** Neither ships with the app. With neither, the runner returns `RuntimeMissing`, which is a state the tab explains, not an error, and Import still works. `~/.bun/bin` is added to the PATH at startup beside `~/.cargo/bin`, because a GUI app on macOS does not get the shell's PATH.
- **Always at a commit.** The runner passes `--rev <oid>` of the default branch's head, so the map reads blobs from git and never the working tree: uncommitted edits, untracked files and a changed `architecture.json` in the worktree do not reach it. `architecture.json` is read from the same commit, as ADR 0046 reads `REVIEW.md` from the base branch.
- **Nothing of the repository's or the parent's runs.** The working directory is the managed script folder and the repository root is an argument, so a `bunfig.toml` or `.env` in the repo is never in the runtime's search path. The environment is cleared to `PATH`, `HOME` and `LANG`, which drops `NODE_OPTIONS`, `BUN_*` and every other variable a runtime reads. Bun also gets `--no-env-file` and `--config=` an empty managed file.
- **Bounded.** A run has a 60 s timeout and kills its process group past it. The map file is read only up to 8 MB and stdout and stderr up to 1 MB each; past a cap the run is stopped and its output dropped.
- **Outside the agent pool.** The extractor is not a review agent, so it takes no slot (ADR 0021) and never waits behind reviews. The spawn sits in er-agent only because every program spawn outside the OS-launch modules must.
- **A regenerable cache, `arch-map`.** `repos/<slug>/arch-map.json` keeps the newest four runs keyed by commit and extractor sha, newest first, and drops the oldest past 9 MB. A run is stored only when the map says `er-arch/1`, parses, and names the commit it was asked for; an import is checked the same way. A damaged or foreign cache is replaced by the next typed write, as ADR 0063 allows for any kind; only a newer version is refused.
- **One journal entry per run.** A stored run journals `map_extracted` (or `map_imported`) with its warning count as the subject, inside the same repo lock as the cache write (ADR 0156). A failed run journals `map_extract_failed`. A cache hit and a missing runtime run nothing and journal nothing.
- **A PR overlay runs at the PR head against its merge base, under the base's model.** The overlay passes `--rev <head> --base <merge-base>` and hands the merge base's `architecture.json` in as `--model`, or an empty model when the base has none, so a PR cannot redraw the parts it is judged against. It runs only for a head that already resolves in the local repository: Repo Home starts no fetch, and a PR whose head is missing is shown as unavailable with "Open the PR to fetch it". The overlay is held in memory per head and merge base and is never stored.
- **A head move re-extracts only a mapped repo.** The default-branch watch hands a moved head to the queue, which re-extracts at the new commit only when the repo already has a run in its cache, and coalesces moves that land while one is running. A repo nobody mapped never starts a runtime on its own.

## Considered Options

- **A `bun --compile` sidecar.** It removes the runtime dependency but adds 60 to 90 MB per platform and a signing step, for a tab that works without it through Import.
- **A Rust port of the extractor.** It is the post-1.0 target. Until then the tool is the reference and a port would drift from it.
- **Working-tree mode.** It would show uncommitted code, but it reads files a hostile checkout controls and makes the map change with every edit, so the map no longer belongs to a commit.

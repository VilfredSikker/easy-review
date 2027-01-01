# The repo watcher drops gitignored paths per batch and stays a recursive watch

_Area: front-ends._

_Amended by ADR 0217: the root is watched flat and only top-level trees the repo does not ignore are watched recursively._

A front end watches the reviewed worktree and reloads the tab's diff when files change. A build or a package install in that repo writes thousands of files under trees such as `target/`, `node_modules/` or `dist/`, none of which can appear in the diff. Reporting them reloaded the diff, a `git diff` and a reattach of every sidecar, on every debounce window of the build.

## Decision

- **Each debounced batch is filtered through one `git check-ignore --stdin` call before it is sent,** and a batch whose paths are all ignored sends nothing.
- **`.git/` and `.er/` are filtered by name, not asked about.** The watcher keeps `.git/index` and `.git/refs/` on purpose, since they move when a person stages or commits, and drops the rest of `.git/` and any `/.er/` path before git is asked.
- **When git cannot answer, nothing is ignored.** No repo, no git or a timeout leaves the batch as it was before the filter existed, so a failure costs a reload, never a missed change (ADR 0077).
- **The watch stays recursive from the root.** Watching only the top-level directories that are not ignored would mean re-planning the watches whenever a top-level directory appears, is renamed or becomes ignored, and the debouncer's callback has no handle on the watcher to do that.

## Consequences

- One extra git process runs per debounced batch while files change, not one per file.
- On Linux, notify still adds an inotify watch for every directory under an ignored tree, so a very large `node_modules` can still exhaust `fs.inotify.max_user_watches`, and live updates then stop.

# The repo watcher watches only trees the repo does not ignore, and snapshots are capped

_Area: front-ends._

_Amends ADRs 0097 and 0198._

ADR 0198 kept the repo watcher recursive from the root, so on Linux every directory under an ignored `node_modules/` or `target/` still cost an inotify watch, and a large one could exhaust `fs.inotify.max_user_watches` and stop live updates. A watched file could also be of any size, and its snapshot copied all of it into managed storage.

## Decision

- **The root is watched flat, and each top-level directory the repo does not ignore is watched recursively.** One `git check-ignore` call over the top-level directory names plans the trees. An ignored tree costs no watch at all; `.git` is watched flat with `.git/refs/` recursive, which is all ADR 0198 reports from it.
- **The plan follows the root, and only real changes move it.** The plan keeps each top-level directory's identity (device, inode and birth time) and the root `.gitignore`'s identity, size and mtime. The callback re-plans only when an event's top-level name no longer matches what the plan holds: a directory appeared, went or was replaced, or `.gitignore` was written. A new tree is watched, a tree that became ignored is unwatched, and a replaced tree is watched again. inotify reports opens, so a `read_dir`, the `git status` behind every refresh, or the re-watch's own walk all send an event for the tree they open; re-planning on any event for a directory would re-watch it forever. The watcher sits in a shared plan that the callback reaches through a weak handle, which is the handle ADR 0198 said the callback lacked.
- **Only the top level is planned.** An ignored directory deeper down, such as `packages/app/node_modules/`, is still watched; its writes are still dropped per batch. Planning every level would mean a `check-ignore` per directory walked and re-planning on any directory created anywhere.
- **A snapshot copies at most 4 MiB.** That is the size above which a watched file's content is not shown, so a larger baseline could never be diffed in the view. The save refuses a larger file with its size, and the copy itself stops past the cap, so a file that grows during the copy leaves no temporary and no baseline. The copy takes the source's permissions before it is renamed into place, as `std::fs::copy` did, so an executable watched file does not show a mode change against its own snapshot.

## Consequences

- Files written in the first moments of a new top-level directory, before its watch lands, are not reported; the directory's own event still refreshes the diff, which reads the whole tree.
- A change to `.git/info/exclude` or the global excludes file does not re-plan until a top-level directory or the root `.gitignore` next changes. Neither does force-adding a file inside an ignored top-level directory (`git add -f vendor/x`), which touches only `.git/index`: edits to that file go unreported until the next re-plan. A directory that already holds tracked files when the plan is made is not ignored, so it is watched.
- A re-plan the callback starts cannot surface its error. When a new top-level tree hits the OS watch limit it stays unwatched with nothing shown, where the same failure at start is a watch error. The trees already watched stay in the plan, so they are still unwatched when they go.
- Where the filesystem gives no birth time and reuses the inode, a top-level directory deleted and recreated within one debounce window keeps its stale watch until it next changes.

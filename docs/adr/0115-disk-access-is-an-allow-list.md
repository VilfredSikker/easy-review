# Direct disk access is allowed file by file, and the list only shrinks

_Area: tooling._

_Amends ADR 0063._

ADR 0098 sends disk access behind er-store. While er-engine held most of the reads and writes, the gate could only name the files that had already moved: `er::sidecar_fs` failed a `std::fs`, `fs::`, `File::` or `OpenOptions::` call in a file on its deny list, and a new file was allowed by default. With the engine deleted, the files that still reach the disk are a known set, so the rule turns around. `er::disk_access` fails such a call in any file under a crate's `src/` that is not on `disk-access.allow` in the root `Cargo.toml`. A new file is denied until a reviewer agrees to list it, and a call added to an existing unlisted file fails at once.

## Considered Options

- **Keep the deny list.** It guards only the files someone remembered to add, and every new file starts outside it. After the drain that is exactly where disk access would creep back in.
- **A per-file count budget.** A count can be raised by a prune or accept command, and growth would read as routine. A file is either a disk owner or it is not.

## Consequences

- **The list was seeded from the finder's own output**, not from a judgement of which files ought to reach the disk. An entry records that a file does, not that it should. The front ends' entries are the ones to shrink first.
- **The list only shrinks.** An entry whose file has no finding, including a file that no longer exists, fails as stale, so a file that stops reaching the disk leaves the list in the same change. Adding an entry is a reviewed decision, as with `comment-boundary` (ADR 0007): the change that adds one says why the call cannot go through er-store or a module already listed.
- **Test code is exempt, by the rule the deny list already used, extended to whole files.** An item under `#[cfg(test)]` or a test attribute does not count, and neither does a file reached only through a `#[cfg(test)] mod` declaration, which the gate resolves by following `mod` items (and `#[path]`) from file to file. A test may stage a broken file on disk. `tests/` directories are outside `src/` and are not scanned. A module behind `cfg(any(test, feature = "test-support"))` is production code, because a feature can turn it on outside tests.
- **A file off the list that needs one disk call takes it from the crate that owns it** rather than joining the list: the TUI's start resolves a command-line path through `er_git::canonical_dir` for that reason.

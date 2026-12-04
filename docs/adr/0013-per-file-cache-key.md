# Cache keys are per file

_Area: desktop-protocol._

_Amended by ADR 0072: the desktop has no snapshot and no `poll`; it reads versioned resources._

Each `FileRow` carries a `cache_key`: a content hash of that file's own hunks. Highlight caches and render blocks key on it (highlight cache also on theme and path) rather than on a hash of the whole diff. The whole-diff key meant any edit anywhere re-keyed every file, so one keystroke in one file discarded the highlight cache for all of them — the caches went cold precisely when the review was most active.

## Consequences

- The frontend render-block cache keys by path, not by `FileView` object identity, so it survives snapshot replacement. Keying on identity would silently undo this, since every poll rebuilds the snapshot objects.
- A file's key changes only when its own hunks change. Anything derived per file can be reused across a diff-wide refresh, but anything aggregate (counts, filters, whole-diff hashing for staleness) still needs the diff-level hash.

_Note, 2026-11-29: `FileSnapshot` is gone. The key now rides on er-protocol's `FileRow` and desktop-ui's `FileView`; the decision is unchanged._

## Choices that would surprise a reader

- `compute_diff_hash_fast` uses `DefaultHasher`, which is much cheaper than SHA-256 for per-tick change detection but has no stability guarantee across Rust releases or program runs. It is for in-process change detection only and must never be persisted or compared across processes.
- `compute_per_file_hashes_for` skips the sections of unwanted paths without accumulating or hashing them, and must produce hashes identical to `compute_per_file_hashes` for the paths it keeps. A watch-event refresh only needs hashes for files whose review state is consulted without a user action; hashing the rest is the cost it removes.

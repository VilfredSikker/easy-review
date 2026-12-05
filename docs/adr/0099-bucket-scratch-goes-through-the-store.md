# Bucket directories and scratch files go through the store

_Area: storage._

er-service used to make bucket directories and write `review-files.txt` with raw `std::fs` calls. ADR 0098 sends disk access behind er-store, so the store now makes a bucket directory, a directory below a bucket, and a scratch file in a bucket (`crates/er-store/src/scratch.rs`). The er-service files that called `std::fs` are on `sidecar-fs-deny`, so a raw call there fails `just clippy`.

## Choices that would surprise a reader

- **These three methods return `std::io::Result`.** Their callers put the error in messages a person reads, such as `Failed to create branch managed directory: …`. `StoreError::Io` prints with a `store I/O:` prefix, so returning it would have changed every one of those messages. An I/O failure comes back as the OS error itself, and a refusal comes back as a `StoreError` inside an `io::Error`.
- **A scratch write takes only the names on its own list.** It takes a `RelPath` and text (ADR 0062), has no `ArtifactKey` parameter, writes no envelope, and refuses any path other than a listed name at the bucket root; today the list holds `review-files.txt`. Every listed name is one the registry scan ignores, so a scratch file never shows up as an artifact and an artifact's name cannot be written through this method. `ignore_patterns()` is too wide to serve as the list. It matches `.lock` and `.lease`, and renaming a file over a held `.lock` lets a second writer in (ADR 0057). It also matches files other code writes, such as `ui-annotations.json` and `snapshots/**`.
- **The bucket must sit below the store root.** A bucket comes in as a `Scope::Dir` with an absolute path. The store walks it from the root through `checked_below`, so a bucket outside the root, or one reached through a link, is refused before anything is created. Every bucket a run uses is a managed one below the root; the professor, triage and scoped run tests reach this walk with a managed bucket and pass.
- **Neither a directory nor a scratch write takes the scope lock.** The `std::fs` calls they replace took none. A scratch write is an exception to ADR 0057's rule that every store write takes the lock. That lock exists so two `er` processes cannot interleave a read-modify-write or a pair of related writes, and a scratch write is neither: it replaces one whole file, no read precedes it, and the list keeps `.lock` and `.lease` out of its reach. Taking the lock would let a scoped run time out behind an unrelated artifact writer, which it never did before. A scratch write still renames a uniquely named temporary into place (ADR 0057).

## Consequences

- An empty bucket path is refused, as `Scope::dir` refuses it. Only the tour run can reach these methods with one, because every other caller passes `admit` or its own empty check first. The old `create_dir_all` made `tour-input` relative to the process's working directory; the store writes only below its root, so it cannot keep that.
- A previous scoped overlay that is a link reads as absent. The old read followed the link; the store's read walks the path through `checked_below`, which refuses links, and the read has no size cap, as before.
- A scratch write through a link now fails where `std::fs::write` followed it, because the write walks the path through `checked_below`.
- An empty `er_dir` is refused for the same reason as an empty bucket path: the store writes only below its root.

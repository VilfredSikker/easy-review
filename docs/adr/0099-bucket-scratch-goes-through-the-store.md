# Bucket directories and scratch files go through the store

er-service used to make bucket directories and write `review-files.txt` with raw `std::fs` calls. ADR 0098 sends disk access behind er-store, so the store now makes a bucket directory, a directory below a bucket, and a scratch file in a bucket (`crates/er-store/src/scratch.rs`). The er-service files that called `std::fs` are on `sidecar-fs-deny`, so a raw call there fails `just clippy`.

## Choices that would surprise a reader

- **These three methods return `std::io::Result`.** Their callers put the error in messages a person reads, such as `Failed to create branch managed directory: …`. `StoreError::Io` prints with a `store I/O:` prefix, so returning it would have changed every one of those messages. An I/O failure comes back as the OS error itself, and a refusal comes back as a `StoreError` inside an `io::Error`.
- **A scratch write cannot write an artifact.** It takes a `RelPath` and text (ADR 0062), has no `ArtifactKey` parameter, writes no envelope, and refuses any name that `ignore_patterns()` does not match. The store registry's scan ignores those names, so they are not artifacts, so a file written there never shows up as one, and an artifact's name cannot be written through this method.
- **The bucket must sit below the store root.** A bucket comes in as a `Scope::Dir` with an absolute path. The store walks it from the root through `checked_below`, so a bucket outside the root, or one reached through a link, is refused before anything is created. Every bucket a run uses is a managed one below the root; the professor and triage run tests reach this walk with a managed bucket and pass.
- **Making a directory takes no lock; a scratch write takes the scope lock.** The lock file lives in the bucket directory, so a lock cannot be taken before that directory exists. A scratch write is a store write, so it follows ADR 0057: it takes the write lock and renames a temporary into place.

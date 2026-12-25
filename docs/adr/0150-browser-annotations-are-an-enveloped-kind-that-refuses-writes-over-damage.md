# Browser annotations are an enveloped kind that refuses writes over damage

_Area: storage._

_Amends ADR 0063._

The reviewer's notes on pages in the review browser lived in `ui-annotations.json`, a bare file outside the store. A damaged file loaded as an empty list and the next save replaced it, so the notes were lost without a word. Screenshots were saved as absolute paths in the rows, and a path in a row was read back as given. They now live in `browser-annotations.json`, a registered kind (`browser_annotations`, version 1) written through the store with its envelope and scope lock. The rules live in `er_core::browser_annotations`; the reads and writes in `crates/er-store/src/kinds/browser_annotations.rs`. The service opens the store with `ArtifactStore::new(er_dir)`, where `er_dir` is the bucket from the tab's context, so the bucket is whatever that context names. ADR 0099's walk that checks a bucket lies below the store root is not what guards this kind.

**A damaged or newer file blocks writes.** ADR 0063 lets a typed write replace an unreadable file, because a regenerable sidecar can be rebuilt and the update flows need that to recover. Browser annotations are the reviewer's own words and nothing regenerates them, so for this kind a malformed file, a record that fails validation, or a newer version is a load error, and every write refuses until someone fixes or moves the file. The bytes stay on disk as they were. The `browser_annotations(tab)` resource carries the load error to the desktop, and the Comments tab shows it. The error there is one of a fixed set of reasons that names the file but never a path, so a bucket's location does not reach the page.

**Numbers are stable.** Each note gets `next_number` on its first save, and the counter only rises, so a marker, a prompt and an agent all keep calling a note by the same number after others are deleted. An add with a `client_id` already stored returns the stored row, so a retried save never makes a second note.

**Screenshots are assets named by id.** An image is a PNG at `browser-assets/<asset_id>.png` in the same bucket. The id is checked on construction and the path is built from the id alone, so no record or wire type carries a path, and nothing reads a path a record supplies. The store takes a validated `PngAsset` (signature, header, at most 4096 px a side and 4 MiB), never a byte slice, which keeps `er::store_bytes` (ADR 0062) whole. An add writes the asset first and the record second, and removes the asset if the record write fails.

**The old file is imported once, when the new kind becomes the writer.** ADR 0063 rejects migrating a bare file of a kind on read, because the path is all that would name its kind. `ui-annotations.json` was never a kind, so that rule does not reach it. The import maps every v1 record in file order (numbers 1 to n), copies each `screenshots/<id>.png` that validates into an asset, and writes the new file durably. If that write fails, the assets it copied are removed. The mapping always yields a valid record: text over a bound is cut at a character boundary and ends in ` … [cut on import]`, an origin over its bound is cut with no marker (an origin holds no whitespace), geometry is clamped into range, a context over its bound is dropped, NUL bytes are stripped, and an id that is empty, too long or already taken gets a fresh `ui-v1-<number>`. Nothing is lost by this, because the v1 file and its screenshots are left untouched. A damaged v1 file is a load error that names `ui-annotations.json` and, for a bad record, its v1 id, rather than an empty import.

The import runs on a tab's first load of the bucket, and was turned on in the same change that made the new kind the browser's only writer. Had it run while the browser still wrote the v1 file, it would have copied a snapshot that later v1 notes left behind, and the existing `browser-annotations.json` would have stopped any later import. While a v1 file exists with no new file beside it, every write to the new kind refuses, so no new file can appear ahead of the import and shut it out.

Once `browser-annotations.json` exists, the `browser_annotations` kind never reads the old file again. The v1 resource still reads `ui-annotations.json` until that path is removed.

## Considered Options

- **No import.** The first spec said to ignore the old file, since its only data was test notes. The owner chose the import so the notes already taken survive the switch.
- **Repair or quarantine a damaged file automatically.** Moving it aside would let writes go on, but a reviewer could then add notes to an empty list and not notice the old ones had gone. Refusing keeps the loss visible.

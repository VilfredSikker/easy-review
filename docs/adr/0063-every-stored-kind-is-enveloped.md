# Every stored kind is enveloped

_Area: storage._

_Amended by ADR 0150: browser annotations refuse a write over an unreadable file, and their bare v1 file is imported once._

_Amended by ADR 0155: knowledge docs refuse a write over an unreadable file, or over one with an entry that does not parse or breaks the rules._

_Amended by ADR 0156: the journal refuses an append over an unreadable file, and only Start a new journal replaces it._

_Amended by ADR 0115: `er::sidecar_fs` and its grow-only deny list are replaced by `er::disk_access`, a shrink-only allow list of the files that may reach the disk._

## Context

The store carried two modes into the 1.0.0 work. Agent-written kinds were
stored as bare payload JSON, because agent prompts describe the payload schema
(ADR 0031) and the host wrote what the agent wrote; host-only kinds were
enveloped. Keeping both meant every read path carried a legacy branch, every
kind declared a `WAS_BARE_BEFORE` marker, and a reader could not tell a pre-1.0
file from a direct agent write.

The producers changed. The runner stages agent output and commits it through a
typed store write, er-mcp upload parses the bare bundle in memory and commits
enveloped artifacts, and the recovery API (ADR 0062) restores bytes only
through snapshots. No producer needs a bare file on disk any more.

## Decision

One storage format: a stored artifact is always an envelope. The `Mode`
enum, `Artifact::MODE`, `WAS_BARE_BEFORE` and the legacy parse are gone;
`envelope::parse` requires `kind` and `payload` and rejects a file with
neither, with a malformed reason naming the missing envelope.

A bare file is rejected rather than migrated on read. It has no kind field, so
a migration would have to trust the path to choose one. The registry matches
paths because that is all an unenveloped file offers, but a store read no
longer needs to bet on it. A rejected file stays on disk untouched, so the
user can inspect it; regenerating it or re-uploading through er-mcp replaces
it. A typed write over an unreadable file proceeds and replaces it (only
`NewerVersion` refuses), which is what lets the update flows recover a file
someone edited by hand.

## Consequences

**Good.** Every read has one shape and one version rule. Read paths drop their
per-kind legacy arm, and one table test asserts each of the fifteen production
kinds is written with its own kind and payload.

**Costs.** A pre-1.0 sidecar on disk does not survive the upgrade: it reads as
malformed until it is regenerated or re-uploaded. The rejection message says
so.

## Choices that would surprise a reader

- The registry audit of unaccounted files reports a symlink to a file (`is_file` follows the link) but does not walk a symlinked directory, so a link loop cannot form.
- **`er::registry` has no allow list.** It fails a stored kind no front end registers, or a registered kind nothing reads. A kind the rule cannot see is fixed in the composition, not exempted.
- **A kind is read when it appears in a function that also makes a store read.** Most keys are bound to a local before use, so detection is per function. A store-reading function's return type counts as read, because a loader returns the kind it loaded; a type that appears only as a parameter does not, or a signature mention could satisfy the check.
- **A text artifact is used only when a `RelPath` literal reaches `read_text` or `write_text`,** directly or through a local. `delete_text` on a host file is cleanup, not a use.
- **`er::sidecar_fs` fails a `std::fs`, `fs::`, `File::` or `OpenOptions::` call in a file on its deny list.** Those files read and write sidecars through `er_store::ArtifactStore`, which owns the envelope, the lock and the tmp-plus-rename write. Test code is exempt so a test can stage a broken file on disk. The deny list only grows, and an entry with no findings is not stale, because a migration may add a file before its calls exist. An entry whose file is missing is an error, so moving or deleting a guarded file cannot silently drop the guard.
- **An update that edits a value in place leaves an unreadable file alone.** `store.update` hands its closure `None` for an unreadable file, the same as for an absent one, and refuses a `NewerVersion` file before the closure runs. The finding writes (`sidecar_update` for the lens files, `update_overlay_files` for a scoped overlay) read both as not holding the finding and go on to the next file. A scoped run's host stamp and `workflow_record::update` return an "is unreadable" error instead. None of them rewrites the bytes. A writer that builds a fresh value, such as `workflow_record::begin_arena_run`, still replaces a malformed file as above.

# The store lock covers store writers

_Area: storage._

Every store write takes an OS advisory lock (the one exception is the scratch write in ADR 0099) on `<scope>/.lock`, and a workflow
can hold a lease on `<scope>/.lease` across many writes. The lock binds `er`
store writers only. Agents that rewrite artifacts in place and the er-import
skill do not take it, so it cannot stop them; the tmp-file rename keeps one
write atomic, and the lock exists so two `er` processes cannot interleave a
read-modify-write or a pair of related writes. Readers take no lock: the guard
orders writers, not readers, so a reader can see part of a multi-file commit.

A lease and a write lock are separate files, so a held lease does not block a
store write. The OS releases a dead holder's lock, so a crashed process leaves
the bucket writable and only its holder JSON stays behind. The store root is
local app data; NFS and SMB give weaker `flock` guarantees and are not
supported. Windows uses `LockFileEx` through the same std calls; no CI job runs
it.

## Choices that would surprise a reader

- A store write goes to a temporary named with the pid and a process-wide counter before the rename, and a failed rename removes its temporary. Two writers of one path are normal (a cancel and a run's supervisor, two settings commands), and a shared fixed temporary name would let one rename consume the file the other still means to rename.
- An in-process map records which thread holds each scope directory for each lock kind. OS file locks do not detect a same-thread re-lock, so the map turns one into an immediate error instead of a wait on itself; another thread's entry is ignored and left to the file poll.
- `update` keeps the write guard alive from the read through the write. Dropping it after the closure but before the write lets a second writer interleave a read-modify-write and lose an update, and no test reliably catches that window.
- The lost-update test's closure sleeps briefly to widen the read-to-write window; without it a missing lock would rarely lose an update and the test would pass vacuously.
- The lock-holder tests accept a missing holder JSON on Windows only, because Windows may refuse to read a file another handle has locked.
- **No atomic write uses a fixed `<file>.tmp` name.** Two writers of one path sharing a fixed temporary name consume each other's file during the rename. A write goes through `er_store::atomic::write_atomic` or a unique `<file>.tmp.<pid>.<n>` name, and `just atomic-tmp-check` fails when a fixed name returns (it skips comments and unique names).

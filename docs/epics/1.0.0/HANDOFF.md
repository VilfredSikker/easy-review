# Epic 1.0.0: handover (2026-11-29, phase 6 done)

Phase 6 (consolidate, #400, ADDENDUM-08) is done on `release/v1.0.0` at `5f6b67e97`. Every item is merged and its issue closed; STATUS.md has the PR for each. The coordinator ran from a cloud session, with the builder rules in `docs/epics/1.0.0/coordinator/cloud/RULES.md`.

## What phase 6 left in place

- Front ends depend on er-service and er-protocol only among workspace crates. `er::front_end_deps` and `er::headless_graph` in the lint gate enforce it, and no baseline reaches either (ADR 0067).
- One `ServiceHost` (P84). The app records owner holds the sidebar's records, and the desktop cannot reach its locks by type (ADR 0070). Runs, card asks and the task host's queue are crate-private to er-service; a front end starts a run only through a planner (ADR 0074).
- `route_helpers.rs` and `page_view.rs` are gone (P92). One clock, `er_core::clock`, held by `er::clock_copy` (P82).
- Backend-held state a resource is built from is named `*Record` (CONTEXT.md). desktop-ui has no `*Snapshot` type; `noSnapshotTypes.test.ts` holds that.
- CI now type-checks desktop-ui (`bun run check`).

## Open, for the owner

- **The 1.0.0 release:** the npm packages are at 1.0.0 in their manifests only. Nothing is published or tagged, and the Cargo workspace is still 0.6.5. Cutting the release is the owner's call.
- **Post-1.0.0 epics,** including the CLI changes taken out of this epic: the draft list is `coordinator/post-1.0.0-epics.md` in the local `epic-docs` clone.
- **Ledger:** `coordinator/LEDGER.md` in the local `epic-docs` clone had entries from 2026-11-28 not yet committed; they were never pushed, so this session could not add to it.
- **Old P80.1 branches** from before the rebuild still hold the MCPJam commit; whether to delete them is the owner's call.
- **Follow-up not yet an issue:** `npm/skills` has no CI job, so its tests (including the decision 9 storage-path guard) run only locally.

## Feature Board changes still to apply

This session could not read the board either. From a session that can, with a fresh get for `if_version` before each write, never setting `prUrl`, and status only `in_progress` or `done`:

- Phase-5b tasks P63 to P77 (initiative `easy-review--release-1-0-0`): `done`, PR links from STATUS.md in `sources`, a log line "merged; #<issue> closed"; the phase-5b milestone's `completedAt` to 2026-11-25.
- Phase-6 tasks: every item to `done` with its PR links from STATUS.md and a log line each; the phase-6 milestone's `completedAt` to 2026-11-29.
- The post-1.0.0 epics: status `explored`.

# The skills package is held to the app it describes

_Area: tooling._

The agent skills in `npm/skills` tell an agent where the app keeps its files
and how to handle a review export. An agent follows them literally, so tests
hold them to what the app actually writes, and the scripts they call treat
what they read from a review as untrusted.

## Choices that would surprise a reader

- **er-respond's handling rules must equal the export preamble.** The rules live
  in the skill and in `HANDLING_RULES` in
  `crates/er-engine/src/review_export.rs`; an agent may read either, so a test
  fails when they drift.
- **No skill may name a pre-v1 storage path.** 1.0.0 writes nothing under the
  0.6 data folders or the pre-1.0 config folder (it imports the old project
  list once), so a skill naming one sends an agent to files the app no longer
  writes. The test reads the built copies, so it relies on the sync test in the
  same file running first.
- **`scripts/er-freshness-check.sh` verifies the base is a real git ref before
  using it.** The base comes from a review file in the repository, which a
  crafted repository controls.
- **The installer decides it is interactive from `stdout.isTTY`, not stdin.**
  `bunx` often leaves `stdin.isTTY` false while stdout is a real terminal.

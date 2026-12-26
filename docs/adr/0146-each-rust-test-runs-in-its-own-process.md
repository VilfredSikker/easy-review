# Each Rust test runs in its own process

_Area: tooling._

The Rust suite took 148 s on four cores, and the TUI's 418 tests took 67 s of it while using 11 to 25 s of CPU. More test threads changed nothing. A test that opens a bucket sets the storage root for the whole process and holds a lock while it runs, so under `cargo test` most TUI tests run one after another.

`just test` and CI therefore run the tests with `cargo-nextest`, which starts one process per test. No test waits for another's lock, and the suite takes about 42 s.

## Choices that would surprise a reader

- **Eleven dependencies are optimised in dev builds.** Every process that highlights code builds the syntax set again, which takes 2 s unoptimised and 0.5 s optimised. Without this, nextest saves only 29 s. The packages are the ones that build spends its time in; with only six of them the suite took about 9 s longer.
- **There are more test processes than cores.** Many tests wait on a timeout or a child process, so four cores are idle with four tests. `.config/nextest.toml` sets 12.
- **`arena_timing` starts early,** right after the timing tests below. It takes 11 s, mostly asleep, so starting it last would leave the other cores idle at the end. It can share the machine because its limit is three times the expected time.
- **A test named `…_takes_under_…` runs alone, and first.** It times work on the shared runner, so `.config/nextest.toml` gives it every test thread. In CI, among eleven other processes on four cores, the activity ring rewrite took 51 ms against its 50 ms debug limit; on an idle machine it takes about 9 ms. It starts before `arena_timing`, because a test that needs every thread waits for all running tests to finish, and later in the run that drain added up to 20 s.
- **Doc tests run in a second command.** nextest does not support them, and ours prove that code which must not compile does not. `scripts/rust-tests.sh` skips them when its arguments pick single tests or targets, and for `er-tui`, which has no library for cargo to document.
- **A local install uses thin LTO, a release uses full LTO.** Rebuilding after an edit takes 57 s instead of 161 s, for a binary about 13% larger. The wrapper scripts set it, so the release workflow, which calls cargo or the signing script directly, is unaffected. A build that makes a DMG keeps full LTO, because it leaves the machine.

## Consequences

- A test cannot rely on state another test left in the process. One that passes under nextest can still fail under `cargo test`, where the locks matter, so the locks stay.
- CI's build cache is keyed on `Cargo.toml` as well. Its own key leaves out the profiles, so after a profile change it would restore a build cargo cannot use and never save the new one.
- `cargo test` still works and runs the same tests.

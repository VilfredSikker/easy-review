# Development Guide

Building, testing, and releasing easy-review. For user-facing docs see the [README](../README.md).

Cargo workspace at the repo root:

| Crate / package | Output | Role |
|-----------------|--------|------|
| `er-service` | library | The service both front ends drive: state, use cases and workflows |
| `er-tui` | `er` binary | Terminal UI |
| `er-desktop` | `er-desktop` binary | Tauri desktop shell |
| `er-mcp` | `er-mcp` binary | MCP stdio server exposing the PR review API |
| `desktop-ui` | Vite bundle | Svelte frontend (bundled by Tauri at build time) |

Run Rust commands from the **repo root** unless noted. Prefer scoped builds — compiling the whole workspace pulls in Tauri and can bloat `target/` to tens of GB.

## Install development dependencies

From a fresh checkout, run:

```bash
just install-deps
```

This fetches Rust workspace crates with `Cargo.lock` and installs the desktop
frontend from `desktop-ui/bun.lock`. It requires Rust 1.98 or newer and Bun.
When missing, it installs the Tauri CLI 2 and `cargo-nextest` with Cargo. It does not install Rust,
Bun, or system packages. Tauri may also need platform build libraries described
in the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

The recipe updates `desktop-ui/node_modules` whenever invoked. If that path is
a symlink, Bun preserves the symlink and updates its shared target. Stop any
development server that uses those dependencies before running the recipe. The
npm packages under `npm/` and `tools/` use Node's built-in test runner and need
no separate install for source tests. The MCP launcher declares optional
published platform binaries for distribution; this recipe fetches its Rust
source dependencies instead.

## Cargo aliases

Defined in [`.cargo/config.toml`](../.cargo/config.toml). Each alias runs [`cargo er <task>`](../.cargo/bin/cargo-er), which execs the matching script. Add `.cargo/bin` to your `PATH` once (e.g. [`direnv allow`](../.envrc) if you use direnv, or `export PATH="$PWD/.cargo/bin:$PATH"`).

| Alias | Script | Use for |
|-------|--------|---------|
| `cargo tui-build` | `scripts/er-tui.sh build -p er-tui` | Dev build of terminal `er` → `target/tui/` |
| `cargo tui-release` | `scripts/er-tui.sh build --release -p er-tui` | Release build → `target/tui/release/er` |
| `cargo tui-install` | `scripts/er-tui.sh install --path crates/er-tui` | Install `er` to `~/.cargo/bin` |
| `cargo tui-test` | `scripts/er-tui.sh test -p er-service -p er-tui -p er-store` | Fast tests (no desktop) |
| `cargo tui-run` | `scripts/er-tui.sh run -p er-tui` | Run TUI from repo root |
| `cargo tui …` | `scripts/er-tui.sh …` | Passthrough to scoped cargo |
| `cargo er-dev` | `scripts/tauri-dev.sh` | Desktop dev (`target/desktop/`) |
| `cargo desktop-release` | `scripts/tauri-build.sh` | Desktop `.app` + `.dmg` bundle (ad-hoc) |
| `cargo desktop-sign-release` | `scripts/tauri-sign-release.sh` | Developer ID signed + notarized `.app` / `.dmg` |

Extra args append: `cargo tui-build --release`, `cargo er-dev --logs arena`.

## Wrapper scripts (recommended)

| Script | `CARGO_TARGET_DIR` | Purpose |
|--------|-------------------|---------|
| [`scripts/er-tui.sh`](../scripts/er-tui.sh) | `target/tui` | TUI and library builds and tests |
| [`scripts/tauri-dev.sh`](../scripts/tauri-dev.sh) | `target/desktop` | Tauri dev server |
| [`scripts/tauri-build.sh`](../scripts/tauri-build.sh) | `target/desktop` | Desktop release bundle (`.app` + `.dmg`, ad-hoc) |
| [`scripts/tauri-sign-release.sh`](../scripts/tauri-sign-release.sh) | `target/desktop` | Signed + notarized release (Developer ID) |
| [`scripts/cargo-gc.sh`](../scripts/cargo-gc.sh) | — | Prune bloated `target/debug` (auto-run from dev scripts) |

```bash
./scripts/er-tui.sh build -p er-tui
./scripts/er-tui.sh test -p er-service -p er-tui -p er-store
./scripts/er-tui.sh run -p er-tui -- --filter '*.rs'
./scripts/tauri-dev.sh --logs arena
./scripts/cargo-gc.sh              # manual reclaim; --force also drops target/desktop
```

## Rust tests

`just test` runs the tests with [`cargo-nextest`](https://nexte.st) through [`scripts/rust-tests.sh`](../scripts/rust-tests.sh), then the doc tests, which nextest does not run. `just install-deps` installs nextest. Without it the script falls back to `cargo test`: the same tests, several times slower. ADR 0146 has the reasons.

```bash
just test                                          # every crate but er-desktop and er-lint-gate
./scripts/er-tui.sh test -p er-tui findings_tests  # one crate, filtered by name
```

## Per-crate: local dev

### `er-service` (library)

No binary — build via dependents or check directly.

```bash
# Dev
cargo check -p er-service
cargo test -p er-service
./scripts/er-tui.sh test -p er-service

# Debug logging (agent runs). On only when ER_DEBUG is 1 or true.
ER_DEBUG=1 ./scripts/er-tui.sh run -p er-tui   # keeps each agent run's full transcript in <er dir>/debug-agent.log
```

### `er-tui` (terminal `er`)

```bash
# Dev
cargo tui-build                                # or: ./scripts/er-tui.sh build -p er-tui
cargo tui-run -- --pr 42                       # pass CLI args after --
cargo tui-test
ER_DEBUG=1 cargo tui-run

# Install to ~/.cargo/bin
cargo install --path crates/er-tui

# Release (local)
./scripts/er-tui.sh build --release -p er-tui
# → target/tui/release/er
```

### `er-desktop` (Tauri app)

```bash
# Dev (recommended — sets ER_LOG, isolated target/desktop)
./scripts/tauri-dev.sh
./scripts/tauri-dev.sh --logs arena
./scripts/tauri-dev.sh --logs=arena,profile

# Dev (cargo alias — same as tauri-dev.sh)
cargo er-dev
cargo er-dev --logs arena

# Dev (manual)
cd crates/er-desktop && cargo tauri dev
```

**Profiling (opt-in):**

```bash
ER_DESKTOP_PROFILE_POLL=1 ER_LOG=profile ./scripts/tauri-dev.sh
```

Rust logs `er-desktop kind=…` to stderr; the webview logs `[er-profile]` to devtools console. See [`crates/er-desktop/agent.md`](../crates/er-desktop/agent.md) for log groups.

**Main-thread stall log (any build, opt-in):** in the inspector (right-click → Inspect Element; release builds have it) run `__erPerf.enable()`, which sets `localStorage.erProfilePoll = "1"` and reloads; `__erPerf.disable()` turns it off. The command palette's "Toggle performance log" does the same. To skip the inspector, build with `ER_DESKTOP_PROFILE_POLL=1 just install-desktop`. When off, only the `__erPerf` stub is installed. Stalls of 10 s or more are ignored (sleep or window occlusion), and span fields should be numbers or enum-like strings only, since slow spans reach the log file.

1. Idle 5 s, hover down the file list, scroll a large diff, then switch Overview → Diff → Tour and back a few times.
2. Run `copy(__erPerf.json())` and send the result: per-kind count, total, max and p95 over the last 60 s, and the last 50 stalls with the profile marks, last input and view around each.
3. Without the inspector, send the `[er-perf]` lines from `~/Library/Logs/com.reshape.easy-review/` (a summary every 30 s, plus rate-limited stalls); with `ER_LOG` set they reach the file only if it includes `app`.

**GitHub usage report (any build):** the app counts every `gh` call in memory, by command shape and caller (background or user), with the rate-limit headers `gh api` returns. To send it, run "Copy GitHub usage" from the command palette and paste the JSON: the top shapes this hour and last, a per-minute `gh api rate_limit` sample, and the last 200 calls. Shapes carry no titles, bodies or tokens; owner, repo, PR numbers, shas and branch names are placeholders. Each minute with calls also writes a `[er-github] gh usage:` line to `~/Library/Logs/com.reshape.easy-review/`, and the rate-limit notice's log line lists the top shapes. For one line per call in that file, run "Turn on GitHub call log" from the palette; it stays on across restarts until turned off. To measure one call's GraphQL cost, compare `gh api rate_limit --jq .resources.graphql.used` before and after running it. ADR 0118.

Wrap hot code in `profileSpan(kind, fn)` or `profileStart(kind)` (`desktop-ui/src/lib/perf/span.ts`) to add it to the summary.

### `desktop-ui` (frontend only)

Storybook / Vite without the Rust backend:

```bash
cd desktop-ui
bun install
bun run dev          # http://localhost:5183
bun run storybook    # http://localhost:6006
bun run check        # svelte-check on TypeScript 7
bun test src         # unit tests
```

The type check runs on TypeScript 7 (`@typescript/native`), which takes about a third of the time. The `typescript` package is on 6.0, the major SvelteKit 3 requires; typescript-eslint accepts up to 6.0 and not 7 yet. Move it to 7, and drop the alias, once typescript-eslint accepts 7. `bun run check` runs `svelte-kit sync` first, because the `tsconfig.json` extends the `$app/tsconfig` that SvelteKit generates. `svelte-check` calls its TypeScript 7 support experimental: if a result looks wrong, compare it with `bunx svelte-check --tsconfig tsconfig.json`.

CI installs the Bun version named in `.bun-version`. Bump it on purpose and run `bun run test` under the new version first: Bun 1.5 started setting `import.meta.env.DEV` in tests, which broke tests that passed under 1.4.

`just test-ui-browser` runs `desktop-ui/browser-tests`, which `just test-ui` skips. Playwright pins one headless shell build per version, so the script first runs `playwright install chromium-headless-shell`, which fetches the build matching `desktop-ui/bun.lock` (about 100 MB) and skips it when present. Set `PLAYWRIGHT_BROWSERS_PATH` to keep the download out of `~/.cache/ms-playwright`, which other checkouts share. CI runs them in the `Desktop UI browser tests` job, caching the headless shell by Playwright version, when `desktop-ui`, `crates/er-desktop/src/page_runtime.js` or `tests/fixtures/browser` changes.

`just test-er-map` runs the er Map tests in `tools/er-arch-map/test` with `node --test` (Node 22). The page tests launch a local Chrome through the Playwright package that `desktop-ui` pins, so the script installs `desktop-ui` first if it has no `node_modules/playwright`; `ER_PLAYWRIGHT_FROM` points them at another folder that has it. CI runs them in the `er Map` job when `tools/er-arch-map` changes.

With Storybook running, `just check-overview-overflow` loads the Overview stories at five widths and fails on horizontal overflow. Set `CHROMIUM_PATH` to a Chromium binary; `OVERVIEW_STORYBOOK_URL` overrides the default `http://127.0.0.1:6006`.

With Storybook running, `just check-document-previews` drives the Document Preview stories and fails if a preview does not span the diff column, grow when its image loads or switch back to the raw diff. It uses the Chromium that Playwright installs (`just test-ui-browser` fetches the headless shell); `DOCUMENT_STORYBOOK_URL` overrides the same default address.

## Desktop UI pages

`desktop-ui` is a SvelteKit single-page app, and the URL says where the window
is. Why it is shaped this way, including what each layout owns and the ledger
of kept effects, is [ADR 0161](adr/0161-the-desktop-front-end-is-sveltekit-pages-and-layouts.md).

**Routes.** The files are under `desktop-ui/src/routes/`, and they stay thin:
they take the URL and context and hand them to components in
`desktop-ui/src/lib/`. Layouts own what pages share, and a page holds only the
resource keys it draws. `desktop-ui/src/lib/nav/routes.ts` is the pure mapping
between an `AppRoute` and a URL, in both directions.

**Who may import `$app`.** `desktop-ui/eslint.config.js` enforces it: nothing
in `src/lib` imports `$app/*`, only route files read `$app/state`, and only the
root layout imports `$app/navigation`, to build the Navigator. Everything else
moves through the Navigator (`desktop-ui/src/lib/nav/navigator.ts`), taken
from context: `nav.go`, `nav.leave` or a link to `nav.href(route)`.

**Nothing runs a load by accident.** `desktop-ui/src/app.html` turns data and
code preloading off on `<body>`, and the lint bans `invalidate`,
`invalidateAll`, `refreshAll`, `preloadData` and `goto` with `invalidateAll`.
No `load` function touches the backend; page data is pushed (ADR 0072).

**The route follower.** `desktop-ui/src/lib/nav/routeFollower.ts` keeps the URL
and the service's active tab in step, and is not an effect. After a navigation
it checks that the tab or project exists and sends `select_tab`. When a `tabs`
value is accepted it moves the URL to follow a tab the service changed. A new
way to open or close a tab needs no navigation of its own: end it in a `tabs`
push and the follower does the rest.

**Adding a page.**

1. Add the route file under `desktop-ui/src/routes/`, inside the layout that
   owns what it shares.
2. Add it to `AppRoute` and to the route tables in
   `desktop-ui/src/lib/nav/routes.ts`, with any query param, and extend the
   round trip in `desktop-ui/src/lib/nav/routes.test.ts`. A choice that is not
   where the reader is stays out of the URL.
3. Read data through the resource store or a context the layout provides, not a
   module store: `er/no-module-state` and `er/no-effect` cover route files.
4. Point every entry to it at the Navigator, and give it a browser test under
   `desktop-ui/browser-tests/` that loads it, reloads it and goes Back.

**A SvelteKit bump** must check `desktop-ui/src/lib/nav/routes.test.ts`, which imports Kit's own
routing and URL decoding by a relative path into `node_modules` to prove the
round trip. Kit does not promise those paths.

**The page perf gate.** `desktop-ui/browser-tests/pagesPerf.test.ts` drives the
built app over a fake backend. Its counters (refetches, mode sends, list mounts,
keys held, wrong frames) and its heap ratio fail the run everywhere, CI
included. Its Tour and Diff switch timings are printed everywhere and fail only
under `just perf-pages`; run it on an idle machine. The budget, held in
`TIMING_BUDGET` in that file, is a p95 of at most 50 ms from keypress to first
visible row, at most 2 frames for every switch and no long task over 50 ms.
Loosening a budget amends ADR 0161.

## Per-crate: release build

### `er-tui` → `er` binary

```bash
./scripts/er-tui.sh build --release -p er-tui
# Binary: target/tui/release/er

cargo build --release -p er-tui
# Binary: target/release/er
```

Release profile uses LTO + strip ([`Cargo.toml`](../Cargo.toml) `[profile.release]`). `just install`, `just build-release` and `just install-desktop` use thin LTO instead, which builds in about half the time and makes `er` about 13% larger. Set `CARGO_PROFILE_RELEASE_LTO=fat` to build what a release ships. First release build is slow; incremental rebuilds are faster.

### `er-desktop` → desktop app bundle

```bash
./scripts/tauri-build.sh              # or: cargo desktop-release (target/desktop)
cargo desktop-release

# macOS output (after build):
#   target/.../bundle/macos/Easy Review.app
#   target/.../bundle/dmg/Easy Review_*.dmg  (when ER_SKIP_DMG=0)
```

Requires `cargo-tauri` and platform deps (WebKit/GTK on Linux). `tauri-build.sh` is for **local** builds (ad-hoc sign). For a Gatekeeper-clean downloadable `.dmg`, use the signed release flow below.

## macOS signed release (Developer ID + notarization)

Use this when shipping a desktop `.dmg` others can open without right-click → Open.

### One-time setup

1. Apple Developer Program membership.
2. Create a **Developer ID Application** certificate (G2 Sub-CA) at
   [Certificates](https://developer.apple.com/account/resources/certificates/list) — not Apple Development,
   not App Store Distribution, nothing under Services.
3. Install the `.cer` into your login keychain. Confirm:

   ```bash
   security find-identity -v -p codesigning
   # expect: "Developer ID Application: … (TEAMID)"
   ```

4. Create an [app-specific password](https://appleid.apple.com) for notarization,
   and save it in a notarytool keychain profile. notarytool prompts for the
   password, so it never reaches a command line:

   ```bash
   xcrun notarytool store-credentials easy-review-notary \
     --apple-id you@example.com --team-id TEAMID
   ```

5. Credentials file (gitignored — never commit):

   ```bash
   cp .env.signing.example .env.signing
   # edit: APPLE_KEYCHAIN_PROFILE (the profile name above)
   ```

   The script notarizes with, in order: `APPLE_KEYCHAIN_PROFILE`, an App Store
   Connect API key (`APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_PATH`),
   or `APPLE_ID` + `APPLE_PASSWORD` + `APPLE_TEAM_ID`. Only the last puts a
   secret on notarytool's command line. Why: ADR 0207.

   `APPLE_SIGNING_IDENTITY` is optional if only one Developer ID Application identity exists.

### Build a signed + notarized release

```bash
just sign
# or: just sign-release-desktop
# or: ./scripts/tauri-sign-release.sh / cargo desktop-sign-release
```

Output:

- `target/desktop/release/bundle/macos/Easy Review.app`
- `target/desktop/release/bundle/dmg/Easy Review_<version>_aarch64.dmg` (or `_x64`)

Do **not** use `./scripts/tauri-build.sh` for distribution — it ad-hoc re-signs and would wipe Developer ID.

### Signing in CI

The release workflow's `build-desktop` job runs the same script, so it needs the
identity's **private key** on the runner, not just its name. Export the
certificate once and store it as a secret:

```bash
# Keychain Access → My Certificates → your "Developer ID Application" →
# right-click → Export… → .p12, and set an export password.
base64 -i DeveloperID.p12 | pbcopy   # paste as APPLE_CERTIFICATE
```

Repository secrets (Settings → Secrets and variables → Actions):

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | base64 of the exported `.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | the export password you set |
| `APPLE_API_KEY` | the App Store Connect API key's id |
| `APPLE_API_ISSUER` | the key's issuer id |
| `APPLE_API_KEY_P8` | the contents of the downloaded `AuthKey_<id>.p8` |
| `APPLE_TEAM_ID` | optional, as locally |
| `APPLE_SIGNING_IDENTITY` | optional, as locally |

CI notarizes only with the API key, which the job writes to a file in the
runner's temp directory; it takes no Apple ID password (ADR 0207). Create the
key in App Store Connect → Users and Access → Integrations, with the Developer
role. With the certificate set but no API key, the DMG job fails and the release
still ships the TUI (ADR 0203).

Without `APPLE_CERTIFICATE` the job skips the build and the release publishes
the TUI binaries with no DMG — upload a locally signed one with
`gh release upload v<version> "target/desktop/release/bundle/dmg/"*.dmg`.

### In-app updates

The desktop installs updates through `tauri-plugin-updater`, which accepts
only an archive signed by the key whose public half is in `tauri.conf.json`
(`plugins.updater.pubkey`). Why it is built this way: ADR 0043. One-time setup:

```bash
cargo tauri signer generate -w ~/.tauri/easy-review-updater.key
# paste the printed public key into tauri.conf.json → plugins.updater.pubkey
```

The signing script drops an updater archive signed by any other key, since no
installed app would accept it.

| Secret | Value |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | contents of `~/.tauri/easy-review-updater.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the password chosen at generation |

Losing the private key strands every installed desktop: a new key needs a new
pubkey, which only a manual download can deliver. Keep it in a password
manager. Without the secret the release ships no `latest.json`: clicking the
sidebar pill shows "Update failed — open release", and a second click opens the
release page.

The TUI needs no key: `er update` checks the archive against the release's
`SHA256SUMS`, which the release job writes.

### Verify

```bash
codesign -dv --verbose=4 "target/desktop/release/bundle/macos/Easy Review.app"
spctl -a -vv "target/desktop/release/bundle/macos/Easy Review.app"
```

### Check on a Mac before a release

The main webview's Content Security Policy allows only the hosts ADR 0207
lists, so a flow that reached another host fails without an error page. In a
signed build, check that:

- the review browser opens a local dev server and a remote preview, and
  navigates, parks and shows annotations;
- the sidebar's update pill finds, downloads and installs an update;
- a PR description with a GitHub screenshot and a private attachment shows
  both images, and an image from another host shows its placeholder;
- avatars load, and sign-in from the empty state opens GitHub in the system
  browser.

### Notarization stuck on “In Progress”

First submissions (especially on a new Developer ID) can sit in Apple’s queue for **hours to a few days**. That is normal.

1. Ctrl+C if the script is waiting forever — the signed `.app` is already on disk.
2. Check status (do **not** start another upload while one is In Progress):

   ```bash
   set -a && source .env.signing && set +a
   xcrun notarytool history --keychain-profile "$APPLE_KEYCHAIN_PROFILE"
   xcrun notarytool info <submission-id> --keychain-profile "$APPLE_KEYCHAIN_PROFILE"
   ```

3. When status is **Accepted**:

   ```bash
   xcrun stapler staple "target/desktop/release/bundle/macos/Easy Review.app"
   # then re-run ./scripts/tauri-sign-release.sh to pack/notarize the DMG,
   # or wait until a DMG-only mode exists
   ```

4. If **Invalid**, fetch the log:

   ```bash
   xcrun notarytool log <submission-id> --keychain-profile "$APPLE_KEYCHAIN_PROFILE"
   ```

5. Still In Progress after ~7 days → Apple Developer Forums (Notarization) with the submission id.

### Env knobs

| Variable | Default | Meaning |
|----------|---------|---------|
| `ER_SKIP_DMG` | `0` | Set `1` to skip DMG |
| `ER_SKIP_INSTALL` | `1` | Set `0` to also copy into `/Applications` (keeps Developer ID; no ad-hoc re-sign) |
| `ER_SKIP_OPEN_DMG` | `1` | Set `0` to open the DMG in Finder |
| `ER_SKIP_NOTARIZE` | `0` | Set `1` to sign only (Gatekeeper will still warn) |
| `ER_SIGNING_ENV` | `.env.signing` | Alternate credentials file path |

Reference: [Tauri macOS signing](https://v2.tauri.app/distribute/sign/macos/).

### `desktop-ui` → static assets

```bash
cd desktop-ui
bun run build        # dist/, the SvelteKit single-page build
```

The build fails when SvelteKit or Svelte prints a warning, and CI runs it in the `Desktop UI lint` job. The harness pages under `browser-tests/` and Storybook load `vite.base.ts`, which has no SvelteKit plugin, because SvelteKit's dev server does not serve a plain `.html` page and Storybook refuses the plugin.

## Whole workspace

Use when touching multiple crates or before a large merge. **Slow** — compiles Tauri and all test binaries.

```bash
# Dev
cargo check --workspace
cargo test --workspace
cargo build --workspace

# Release
cargo build --workspace --release

# Lint / format
just clippy
cargo fmt --all -- --check
```

## Lint gates

Both halves of the repo lint through a ratcheted gate: a new violation fails,
and so does a fixed one until its baseline is pruned. Why it is shaped this way
is [ADR 0038](adr/0038-lint-is-a-ratcheted-gate.md).

```bash
just clippy          # Rust: every diagnostic fails except the budgeted lints
just clippy-prune    # after fixing budgeted warnings, shrink the budget
just clippy-accept   # take new budgeted warnings into the budget (the diff is reviewed)

just lint-ui         # desktop-ui: ESLint errors against the suppressions, warnings against the budget
just lint-ui-prune   # after fixing baselined violations
cd desktop-ui && bun run lint -- --accept-warnings   # take new warnings into the budget
cd desktop-ui && bun run lint:raw                    # every violation, baselines ignored
```

`cargo clippy -- -D warnings` fails on the budgeted lints, which are
warnings by design; use `just clippy`.

The gate also runs static rules over every crate source, each under its own
code. `er::disk_access` fails a direct `std::fs`, `File::` or `OpenOptions::`
call in any file off `disk-access.allow` in the root `Cargo.toml`; review keeps
the list from growing, an entry with no call fails as stale, and test-only code is exempt
(ADR 0115). `er::store_bytes` fails an `er-store` function that takes written
bytes, `er::clock_copy` fails a second `now_epoch_ms` or `now_epoch_secs` (or the
names they had) outside `er_core::clock`, `er::front_end_deps` fails er-tui, er-desktop or er-mcp when a
normal, build or dev dependency (any target table, renames resolved) names a workspace crate
other than er-service and er-protocol (a test takes the adapters' fixtures from `er_service::test_support`), `er::headless_graph`
fails when `notify` is reachable from er-service's normal dependencies, and the spawn rules fail a process spawn
outside its home.
`er::registry` fails a stored kind used but never registered, a registered kind
nothing reads, or a text artifact read or written with no `register_text`; it
has no allow list, so a kind it cannot see is fixed in the composition.
`er::core_io` fails a filesystem, process, thread or channel path in
`er-core`, a `glob::glob` walk, a `crate::arena` path outside the arena module,
and a dependency outside that crate's allow-list. `er-protocol` has an
allow-list of its own (`serde`, `ts-rs`), so the wire types stay a leaf crate.

The TypeScript in `desktop-ui/src/lib/protocol/generated/` is generated from
`er-protocol` by `just protocol-gen`; ESLint skips it and nobody edits it by
hand. `just protocol-check` (part of `just ci`, and a CI job) exports into a
temporary directory and fails on any difference. On a merge conflict in those
files, regenerate them. No wire type carries ts-rs's `export` attribute: it
would make `cargo test` write bindings into the tree, which a test in
`er-protocol` and CI's clean-tree step after `cargo test` both catch.

Writes that must be atomic go through `er_store::atomic::write_atomic`, whose
temporary name carries the pid and a process-wide counter. A fixed
`<file>.tmp` name lets two writers of one path consume each other's file:

```bash
just atomic-tmp-check   # fails on a fixed temporary name; comments and unique names are ignored
```

It matches `with_extension("…tmp")` and one-line `format!("…tmp")`. Comment lines
and plain string literals — test expectations, fake scripts — do not match, but a
test that builds a fixed name with `format!` is flagged like production code:
build such an expectation from plain parts, or go through the helper. CI runs it
in the Clippy job.

Disable one site, with the reason, rather than growing a baseline:

- Rust: `#[expect(clippy::lint, reason = "…")]`. It fails once the lint stops
  firing, so it cannot go stale. Use `allow` only where the lint fires under one
  cfg and not another.
- TypeScript: `// eslint-disable-next-line <rule> -- <why>`. In Svelte markup,
  wrap the element in `<!-- eslint-disable <rule> -- <why> -->` …
  `<!-- eslint-enable <rule> -->`, since a comment between a tag's attributes is
  invalid. Unused disables are errors.

Unused-on-purpose names start with `_` in TypeScript.

## Releasing the TUI (`er`)

Published releases are **terminal `er`** archives and a **macOS desktop `.dmg`** (Apple Silicon), built by [`.github/workflows/release.yml`](../.github/workflows/release.yml) on tag push. `er-mcp` ships only to npm, as the `easy-review-mcp` platform packages. CI builds the signed + notarized DMG only when the `APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD` secrets are set ([Signing in CI](#signing-in-ci)); without them the DMG job skips its build and still reports success, and the release ships without a DMG. In that case build it with [`just sign`](#macos-signed-release-developer-id--notarization) and attach it with `gh release upload <tag> target/desktop/release/bundle/dmg/*.dmg`.

**Maintainer flow:**

```bash
# 1. Bump the version in Cargo.toml ([workspace.package] version) and
#    crates/er-desktop/tauri.conf.json; the release job fails if either
#    differs from the tag
# 2. Commit, tag, push
git tag v0.3.0
git push origin main
git push origin v0.3.0
```

CI builds `er-tui` for `x86_64-apple-darwin`, `aarch64-apple-darwin`, and `x86_64-unknown-linux-gnu`, packages `er-<target>.tar.gz`, and creates a GitHub Release with a `SHA256SUMS` for `er update`. When the updater key is set it also attaches the signed desktop archive and `latest.json` ([In-app updates](#in-app-updates)).

Windows is build-checked, not a supported runtime. The `Windows build` job in CI compiles the service and the TUI there, and no Windows archive is published.

**Local release smoke test:**

```bash
cargo build --release -p er-tui
./target/release/er --help
```

**End-user install** of a published release:

```bash
curl -fsSL https://raw.githubusercontent.com/VilfredSikker/easy-review/main/install.sh | bash
# specific version:
curl -fsSL .../install.sh | bash -s -- --version v0.3.0
```

## `target/` hygiene

`cargo test` / `cargo build` without `-p` compile **er-desktop** into shared `target/`, which can grow to tens of GB (stale `debug/deps` files). Mitigations:

- TUI work → `./scripts/er-tui.sh` (`target/tui`)
- Desktop work → `./scripts/tauri-dev.sh` (`target/desktop`)
- Reclaim disk → `./scripts/cargo-gc.sh` (prunes when `target/debug` exceeds ~8 GB or 80k files)
- Iterate with `cargo check -p <crate>`: it type-checks without generating or linking binaries, so it is faster and writes far less. Run the tests once the change compiles.
- Dev builds keep line tables only, and dependencies carry no debug info (`[profile.dev]` in [`Cargo.toml`](../Cargo.toml)). Backtraces still name file and line. To step through a dependency in a debugger, raise `debug` locally for that build.

## Several agents in one session

A session that runs agents in parallel worktrees (a lead with implementer and
reviewer agents) sets these up itself; nothing in the repo enforces them.

- **One target dir per worktree, never shared between worktrees.** Cargo
  hashes a workspace crate by its path relative to the workspace root and
  judges freshness by file mtimes, so two checkouts of this repo pointed at one
  `CARGO_TARGET_DIR` produce the same artifact names. A build in one worktree
  can then count the other's output as fresh and run the wrong code. Give each
  agent's worktree its own dir; a reviewer may reuse the dir of the worktree it
  reviews. Recipes that go through a wrapper script use the wrapper's dir:
  `scripts/er-tui.sh` sets the worktree's `target/tui` (so do the `cargo tui-*`
  aliases), and the Tauri scripts its `target/desktop`.
- **One lock for heavy checks.** Each agent wraps its `cargo test` and
  `just clippy` runs in `flock` on one lock file the session picks, so they run
  one at a time and parallel agents do not exhaust memory or disk at once.
- **`CARGO_INCREMENTAL=0`.** Each agent exports it next to its
  `CARGO_TARGET_DIR`. An agent runs its checks a few times rather than
  rebuilding on every edit, so it gains little from the incremental cache, and
  `du -sh <target>/debug/incremental` shows what the cache costs. Delete a
  target dir's `debug/incremental` when none of its builds is running.
- **Sharing dependencies needs a content-keyed cache, not a shared dir.** A
  compiler cache such as kache or sccache keys outputs by their inputs, so
  worktrees can reuse each other's dependency builds safely. It restores
  outputs into each target dir: on a filesystem with copy-on-write cloning the
  copies share disk blocks; without it, it saves compile time but not disk.

## Optional: kache compiler cache

Every new worktree or clone builds `target/tui` and `target/desktop` from
nothing. [kache](https://github.com/kunobi-ninja/kache) is a compiler cache
that lets a new checkout reuse crates another checkout already compiled, so
the first build in a fresh worktree is faster. That is the case it helps:
the very first build on a machine is slower while the cache fills, and a warm
checkout's edit-and-rebuild loop is about the same with or without it.

It is a per-machine setup. The repo does not require it, and nothing here
reads its config.

```bash
cargo install kache --locked
mkdir -p ~/.config/kache
printf '[cache]\nlocal_store = "%s/.cache/kache"\n' "$HOME" > ~/.config/kache/config.toml
kache init --no-shell     # sets build.rustc-wrapper in ~/.cargo/config.toml, adds a login service
kache doctor --probe
```

Things that matter here:

- **Keep the store under `~/.cache`.** kache's default store,
  `~/Library/Caches/kache`, is not writable from Claude Code's sandbox;
  `~/.cache` is.
- **Sandboxed builds cannot reach the kache daemon** (its socket is blocked).
  They cache locally without it, and `kache doctor` reports the daemon as
  informational only.
- **Under the sandbox, debug links print
  `dsymutil: error: couldn't create cache file … xcrun_db …`.** That is
  `dsymutil` failing to write its temp cache; the build still succeeds.
- **To rule kache out of a strange build or test failure**, rerun with
  `KACHE_DISABLED=1`.
- **Undo:** `kache daemon uninstall`, then remove the `rustc-wrapper` and
  `[env]` lines `kache init` added to `~/.cargo/config.toml`.

## Repo utility scripts

Run from a **git repo** (or repo root for path-relative tools):

| Script | Purpose |
|--------|---------|
| [`scripts/er-tui.sh`](../scripts/er-tui.sh) | TUI-scoped `cargo` wrapper (`target/tui`, auto GC) |
| [`scripts/tauri-dev.sh`](../scripts/tauri-dev.sh) | Desktop dev launcher (`target/desktop`, `ER_LOG`) |
| [`scripts/cargo-gc.sh`](../scripts/cargo-gc.sh) | Prune bloated Cargo `target/` artifacts |
| [`scripts/atomic-tmp-check.sh`](../scripts/atomic-tmp-check.sh) | Fail on a fixed atomic-write temporary name |

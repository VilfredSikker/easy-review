# easy-review (`er`) — task runner. https://just.systems
#
# `just`            list all recipes (grouped)
# `just <recipe>`   run one
#
# This file is a thin front-end over the existing wrapper scripts and cargo
# aliases — it does not reinvent them. The scripts are the single source of
# truth for the split target dirs (`target/tui` vs `target/desktop`, so a
# desktop/Tauri build never bloats the TUI's incremental cache) and the
# auto cargo-gc. See AGENTS.md "Build / Test / Lint / Run" and CLAUDE.md.
#
# Env passthrough still works, e.g.  ER_DEBUG=1 just run   |   just dev --logs arena
# Pass extra args after the recipe name where it takes `*ARGS`.
#
# Recipes are grouped DEVELOPMENT (dev/tui, dev/desktop) and
# PRODUCTION (prod/tui, prod/desktop). For shipping the desktop app:
#   just build-desktop           bundle the release .app only (ad-hoc)
#   just install-desktop         bundle + copy to /Applications
#   just release-desktop         bundle + install + DMG (ad-hoc)
#   just sign-release-desktop    Developer ID signed + notarized .app/.dmg

set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Short aliases
alias r := run
alias b := build
alias t := test
alias f := fmt
alias l := lint
alias sign := sign-release-desktop

# Bare `just` lists every recipe. The `_` prefix hides this entry from the list itself.
_default:
    @just --list

# Install locked workspace and desktop frontend dependencies. Required toolchains
# are checked first; this never installs Rust, Bun, or other system tools.
[group('dev/setup')]
install-deps:
    ./scripts/install-deps.sh

# ════════════════════════════════ DEVELOPMENT ════════════════════════════════════
# Local dev builds and dev servers. Fast, unoptimized, never installs anything.

# ───────────────────────────────────── TUI ───────────────────────────────────────

# Run the TUI from the current git repo (dev build). Needs a real terminal.
[group('dev/tui')]
run *ARGS:
    ./scripts/er-tui.sh run -p er-tui -- {{ARGS}}

# Build the `er` TUI (debug, unoptimized).
[group('dev/tui')]
build:
    ./scripts/er-tui.sh build -p er-tui

# ─────────────────────────────────── DESKTOP ─────────────────────────────────────

# Run the desktop app in dev mode (Tauri + Vite). `just dev --logs arena` for log groups.
[group('dev/desktop')]
dev *ARGS:
    ./scripts/tauri-dev.sh {{ARGS}}

# Run only the desktop frontend (Vite dev server, no Tauri shell).
[group('dev/desktop')]
dev-ui:
    cd desktop-ui && bun run dev

# Build just the desktop frontend bundle (Vite) — does NOT build the Tauri shell.
[group('dev/desktop')]
build-ui:
    cd desktop-ui && bun run build

# Launch Storybook for the desktop UI components.
[group('dev/desktop')]
storybook:
    cd desktop-ui && bun run storybook

# Check the Overview page for horizontal overflow. Needs Storybook running (just storybook) and CHROMIUM_PATH set to a Chromium binary.
[group('dev/desktop')]
check-overview-overflow:
    cd desktop-ui && bun run scripts/check-overview-overflow.ts

# ══════════════════════════ PRODUCTION · RELEASE · INSTALL ════════════════════════
# Optimized, shippable artifacts. The desktop trio is build → install → release.

# ───────────────────────────────────── TUI ───────────────────────────────────────

# Build the `er` TUI binary (release, optimized) — leaves it in target/tui, no install.
[group('prod/tui')]
build-release:
    ./scripts/er-tui.sh build --release -p er-tui

# Build + install the `er` binary to ~/.cargo/bin (release). The TUI production install.
[group('prod/tui')]
install:
    ./scripts/er-tui.sh install --path crates/er-tui

# ─────────────────────────────────── DESKTOP ─────────────────────────────────────
# All three shell out to scripts/tauri-build.sh (release .app in target/desktop).
# They differ only in what happens after the bundle is built:
#   build-desktop   → bundle only             (ER_SKIP_INSTALL=1)
#   install-desktop → bundle + copy to /Applications
#   release-desktop → bundle + install + DMG  (ER_SKIP_DMG=0)

# Build the release desktop .app bundle only — does NOT install or make a DMG.
[group('prod/desktop')]
build-desktop *ARGS:
    ER_SKIP_INSTALL=1 ./scripts/tauri-build.sh {{ARGS}}

# Build + install the desktop app to /Applications (ad-hoc signed, quarantine cleared).
[group('prod/desktop')]
install-desktop *ARGS:
    ./scripts/tauri-build.sh {{ARGS}}

# Build + install + produce a distributable DMG under target/desktop/release/bundle/dmg.
[group('prod/desktop')]
release-desktop *ARGS:
    ER_SKIP_DMG=0 ./scripts/tauri-build.sh {{ARGS}}

# Developer ID signed + notarized .app/.dmg (needs `.env.signing`).
[group('prod/desktop')]
sign-release-desktop *ARGS:
    ./scripts/tauri-sign-release.sh {{ARGS}}

# ──────────────────────────────────── test ───────────────────────────────────────

# Test every workspace crate but the desktop and the er-lint-gate tool (target/tui — no Tauri build).
[group('test')]
test:
    ./scripts/er-tui.sh test -p er-core -p er-agent -p er-service -p er-tui -p er-git -p er-github -p er-store -p er-protocol -p er-mcp

# Test the desktop (Tauri) backend.
[group('test')]
test-desktop:
    ./scripts/rust-tests.sh -p er-desktop

# Build the Easy Review MCP server (stdio).
[group('dev/mcp')]
build-mcp:
    cargo build -p er-mcp

# Install `er-mcp` to ~/.cargo/bin.
[group('prod/mcp')]
install-mcp:
    cargo install --path crates/er-mcp

# Test the npm launcher (Node 18+).
[group('test')]
test-mcp-npm:
    cd npm/er-mcp && npm test

# Test the skills installer (Node 18+).
[group('test')]
test-skills-npm:
    cd npm/skills && npm test

# Test the Herdr plugin shell entrypoints (Node 18+).
[group('test')]
test-herdr-plugin:
    cd tools/herdr-easy-review && npm test

# Test the desktop frontend (bun).
[group('test')]
test-ui:
    cd desktop-ui && bun run test

# Browser tests for the desktop frontend: installs the headless shell that
# matches the pinned Playwright, then runs desktop-ui/browser-tests (bun).
# PLAYWRIGHT_BROWSERS_PATH picks where the browser lands.
[group('test')]
test-ui-browser *ARGS:
    scripts/browser-tests.sh {{ARGS}}

# The Tour and Diff page gate with its timing budget enforced, for a quiet
# local machine. CI runs the same file and only prints the timings (ADR 0161).
[group('test')]
perf-pages:
    scripts/browser-tests.sh --install-only
    cd desktop-ui && ER_PERF_TIMINGS=1 bun test browser-tests/pagesPerf.test.ts

# er Map tests: the extractor and the page (tools/er-arch-map, node --test).
# The page tests use the Playwright package from desktop-ui and a local Chrome.
[group('test')]
test-er-map *ARGS:
    scripts/er-map-tests.sh {{ARGS}}

# Test install.sh, the release workflow's rights and pins, and the desktop signing script.
[group('test')]
test-release:
    ./scripts/release-tests.sh

# Test the entire workspace (slow — compiles Tauri into target/).
[group('test')]
test-all:
    ./scripts/rust-tests.sh --workspace

# ─────────────────────────────── format & lint ───────────────────────────────────

# Format all Rust code.
[group('lint')]
fmt:
    cargo fmt --all

# Check formatting without writing (CI gate).
[group('lint')]
fmt-check:
    cargo fmt --all -- --check

# Clippy as a gate: every diagnostic fails except the budgeted lints, which are
# ratcheted per file against clippy-warning-budget.json (ADR 0038).
[group('lint')]
clippy *ARGS:
    cargo run -q -p er-lint-gate -- {{ARGS}}

# Shrink the clippy budget after fixing budgeted warnings.
[group('lint')]
clippy-prune:
    cargo run -q -p er-lint-gate -- --prune

# Accept new budgeted warnings into clippy-warning-budget.json (the diff is reviewed).
[group('lint')]
clippy-accept:
    cargo run -q -p er-lint-gate -- --accept-warnings

# Type-check the workspace without producing binaries.
[group('lint')]
check:
    cargo check --all-targets

# Type-check the desktop frontend (svelte-check).
[group('lint')]
check-ui:
    cd desktop-ui && bun run check

# ESLint gate for the desktop frontend: new errors and warnings fail, and a
# fixed baselined violation fails until pruned (ADR 0038).
[group('lint')]
lint-ui:
    cd desktop-ui && bun run lint

# Shrink the frontend lint baselines after fixing baselined violations.
[group('lint')]
lint-ui-prune:
    cd desktop-ui && bun run lint:prune

# Verify agent-facing docs cite files, links and ADRs that still exist.
# Catches the rot that prose acquires silently — see docs/agents/writing-docs.md.
[group('lint')]
docs-check:
    ./scripts/docs-check.sh

# Reject inline comments that cite a change, a review finding, a plan step or a
# tracker number — none of which a later reader can resolve.
# See docs/agents/writing-docs.md, "Inline comments".
[group('lint')]
comments-check:
    ./scripts/comments-check.sh

# Ratchet comment lines per file against comment-budget.json (ADR 0076).
[group('lint')]
comment-gate:
    cargo run -q -p er-lint-gate --bin er-comment-gate

# Shrink the comment budget after deleting comments.
[group('lint')]
comment-gate-prune:
    cargo run -q -p er-lint-gate --bin er-comment-gate -- --prune

# Rewrite the comment budget to the current counts, growth included (renames; the diff is reviewed).
[group('lint')]
comment-gate-accept:
    cargo run -q -p er-lint-gate --bin er-comment-gate -- --accept

# Comment lines per file, most first: where /delete-comments should go next.
[group('lint')]
comment-report:
    cargo run -q -p er-lint-gate --bin er-comment-gate -- --report

# Write the TypeScript for the wire types (er-protocol) into desktop-ui, with
# the `lib/types.ts` barrel that re-exports them. Run it after changing a wire
# type, and on a merge conflict in the generated files or the barrel.
[group('lint')]
protocol-gen:
    cargo run -q -p er-protocol --bin protocol-gen -- desktop-ui/src/lib/protocol/generated desktop-ui/src/lib/types.ts

# Fail when the committed TypeScript or its barrel differs from a fresh export
# of the wire types: a hand edit, or a wire change without `just protocol-gen`.
[group('lint')]
protocol-check:
    ./scripts/protocol-check.sh

# Fail when an atomic write builds a fixed temporary name instead of the shared
# helper (scripts/atomic-tmp-check.sh).
[group('lint')]
atomic-tmp-check:
    ./scripts/atomic-tmp-check.sh

# All static checks: rustfmt, clippy, the frontend type-check and lint gate,
# and the citation checks (docs, inline comments, atomic temp names).
[group('lint')]
lint: fmt-check clippy check-ui lint-ui docs-check comments-check comment-gate atomic-tmp-check

# ───────────────────────────────── aggregates ────────────────────────────────────

# Mirror the GitHub CI gate, plus the checks CI does not run: format, the
# clippy and frontend lint gates, tests, docs, inline comments, atomic temp
# names, the protocol bindings, the headless service build.
[group('ci')]
ci: fmt-check clippy lint-ui docs-check comments-check comment-gate atomic-tmp-check protocol-check test build-service-headless check-desktop

# Build the service the way CI does: its own graph, no Tauri system deps, so a
# service reference to a `watch`-gated module, which a workspace build turns on
# for another crate, fails here and nowhere else.
[group('ci')]
build-service-headless:
    cargo check -p er-service --all-targets

# Check the desktop and the TUI each in its own graph, tests included.
# Resolver 2 unifies er-service's features in a workspace build, so only these
# checks fail when either front end relies on a service feature (`watch`) that
# only another crate turns on.
[group('ci')]
check-desktop:
    cargo check -p er-desktop --all-targets
    cargo check -p er-tui --all-targets

# Fast local pre-commit gate: format the tree, clippy, then the tests.
[group('ci')]
verify: fmt clippy test

# ──────────────────────────────── quality ──────────────────────────────────────
# Code-quality tooling: on-demand mutation testing. See docs/quality-checks.md.

# Mutation-test er-core and er-store on demand, or the crates named (`just mutants er-agent`).
# Only the default run stamps quality/mutants-last-run.txt (not scheduled — see docs/quality-checks.md).
#
# cargo-mutants exits 2 when mutants survive — the usual result, and the reason a baseline is
# wanted at all. Two things conspire to swallow it: just stops the recipe on the first failing
# line, and `set shell` above runs every line under `bash -eu`, which exits before `rc=$?` can
# capture the status. Testing for failure inside an `if` condition sidesteps both — conditions
# are exempt from `set -e`. Only 0 (all caught) and 2 (survivors) count as a completed run;
# anything else leaves the log alone rather than claiming a baseline never produced.
[group('quality')]
mutants *CRATES:
    @command -v cargo-mutants >/dev/null || { echo "missing cargo-mutants — install with: cargo binstall cargo-mutants"; exit 1; }
    @crates="{{CRATES}}"; stamp=0; if [ -z "$crates" ]; then crates="er-core er-store"; stamp=1; fi; pkgs=""; for c in $crates; do pkgs="$pkgs -p $c"; done; if cargo mutants $pkgs; then rc=0; else rc=$?; fi; if [ $stamp -eq 0 ]; then echo "Did not record a run date: only the default run (er-core, er-store) is recorded."; elif [ $rc -eq 0 ] || [ $rc -eq 2 ]; then mkdir -p quality; date +%F > quality/mutants-last-run.txt; echo "Recorded last run in quality/mutants-last-run.txt"; else echo "Did not record a run date: cargo-mutants exited $rc (only 0 = all caught and 2 = survivors are completed runs)."; fi; echo "HTML report: mutants.out/mutants.html"; exit $rc

# Show the age of the last mutation run; exit 1 when stale (default 30 days).
[group('quality')]
mutants-stale *N:
    @scripts/mutants-stale.sh {{N}}

# ──────────────────────────────── maintenance ────────────────────────────────────

# Reclaim disk from bloated cargo target dirs. `just gc --force` also prunes target/desktop.
[group('maint')]
gc *ARGS:
    ./scripts/cargo-gc.sh {{ARGS}}

# Generate sample .er/ AI-review fixtures in the current repo (for testing the overlay).
[group('maint')]
fixtures:
    bash scripts/generate-test-fixtures.sh

# Remove all cargo build artifacts (target/, target/tui, target/desktop).
[group('maint')]
clean:
    cargo clean
    rm -rf target/tui target/desktop

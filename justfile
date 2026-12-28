set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

alias r := run
alias b := build
alias t := test
alias f := fmt
alias l := lint
alias sign := sign-release-desktop

_default:
    @just --list

[group('dev/setup')]
[doc("Install locked workspace and desktop frontend dependencies. Checks the toolchains first and never installs Rust, Bun, or other system tools.")]
install-deps:
    ./scripts/install-deps.sh

[group('dev/tui')]
[doc("Run the TUI from the current git repo (dev build). Needs a real terminal.")]
run *ARGS:
    ./scripts/er-tui.sh run -p er-tui -- {{ARGS}}

[group('dev/tui')]
[doc("Build the `er` TUI (debug, unoptimized).")]
build:
    ./scripts/er-tui.sh build -p er-tui

[group('dev/desktop')]
[doc("Run the desktop app in dev mode (Tauri + Vite). `just dev --logs arena` for log groups.")]
dev *ARGS:
    ./scripts/tauri-dev.sh {{ARGS}}

[group('dev/desktop')]
[doc("Run only the desktop frontend (Vite dev server, no Tauri shell).")]
dev-ui:
    cd desktop-ui && bun run dev

[group('dev/desktop')]
[doc("Build just the desktop frontend bundle (Vite) — does NOT build the Tauri shell.")]
build-ui:
    cd desktop-ui && bun run build

[group('dev/desktop')]
[doc("Launch Storybook for the desktop UI components.")]
storybook:
    cd desktop-ui && bun run storybook

[group('dev/desktop')]
[doc("Check the Overview page for horizontal overflow. Needs Storybook running (just storybook) and CHROMIUM_PATH set to a Chromium binary.")]
check-overview-overflow:
    cd desktop-ui && bun run scripts/check-overview-overflow.ts

[group('dev/desktop')]
[doc("Check Document Preview layout in the Storybook stories. Needs Storybook running (just storybook) and a Playwright Chromium.")]
check-document-previews:
    cd desktop-ui && bun run check:document-previews

[group('prod/tui')]
[doc("Build the `er` TUI binary (release, optimized) — leaves it in target/tui, no install.")]
build-release:
    ./scripts/er-tui.sh build --release -p er-tui

[group('prod/tui')]
[doc("Build + install the `er` binary to ~/.cargo/bin (release). The TUI production install.")]
install:
    ./scripts/er-tui.sh install --locked --path crates/er-tui

[group('prod/desktop')]
[doc("Build the release desktop .app bundle only — does NOT install or make a DMG.")]
build-desktop *ARGS:
    ER_SKIP_INSTALL=1 ./scripts/tauri-build.sh {{ARGS}}

[group('prod/desktop')]
[doc("Build + install the desktop app to /Applications (ad-hoc signed, quarantine cleared).")]
install-desktop *ARGS:
    ./scripts/tauri-build.sh {{ARGS}}

[group('prod/desktop')]
[doc("Build + install + produce a distributable DMG under target/desktop/release/bundle/dmg.")]
release-desktop *ARGS:
    ER_SKIP_DMG=0 ./scripts/tauri-build.sh {{ARGS}}

[group('prod/desktop')]
[doc("Developer ID signed + notarized .app/.dmg (needs `.env.signing`).")]
sign-release-desktop *ARGS:
    ./scripts/tauri-sign-release.sh {{ARGS}}

[group('test')]
[doc("Test every workspace crate but the desktop and the er-lint-gate tool (target/tui — no Tauri build).")]
test:
    ./scripts/er-tui.sh test -p er-core -p er-agent -p er-service -p er-tui -p er-git -p er-github -p er-store -p er-protocol -p er-mcp

[group('test')]
[doc("Test the desktop (Tauri) backend.")]
test-desktop:
    ./scripts/rust-tests.sh -p er-desktop

[group('dev/mcp')]
[doc("Build the Easy Review MCP server (stdio).")]
build-mcp:
    cargo build -p er-mcp

[group('prod/mcp')]
[doc("Install `er-mcp` to ~/.cargo/bin.")]
install-mcp:
    cargo install --locked --path crates/er-mcp

[group('test')]
[doc("Test the npm launcher (Node 18+).")]
test-mcp-npm:
    cd npm/er-mcp && npm test

[group('test')]
[doc("Test the skills installer (Node 18+).")]
test-skills-npm:
    cd npm/skills && npm test

[group('test')]
[doc("Test the Herdr plugin shell entrypoints (Node 18+).")]
test-herdr-plugin:
    cd tools/herdr-easy-review && npm test

[group('test')]
[doc("Test the desktop frontend (bun).")]
test-ui:
    cd desktop-ui && bun run test

[group('test')]
[doc("Browser tests for the desktop frontend: install the headless shell for the pinned Playwright, then run desktop-ui/browser-tests (bun).")]
test-ui-browser *ARGS:
    scripts/browser-tests.sh {{ARGS}}

[group('test')]
[doc("Page perf gate with timing budgets enforced, on a quiet machine (ADR 0161).")]
perf-pages:
    scripts/browser-tests.sh --install-only
    cd desktop-ui && ER_PERF_TIMINGS=1 bun test browser-tests/pagesPerf.test.ts

[group('test')]
[doc("er Map tests: the extractor and the page (tools/er-arch-map, node --test), the page through desktop-ui's Playwright and a local Chrome.")]
test-er-map *ARGS:
    scripts/er-map-tests.sh {{ARGS}}

[group('test')]
[doc("Test install.sh, the release workflow's rights and pins, and the desktop signing script.")]
test-release:
    ./scripts/release-tests.sh

[group('test')]
[doc("Test the entire workspace (slow — compiles Tauri into target/).")]
test-all:
    ./scripts/rust-tests.sh --workspace

[group('lint')]
[doc("Format all Rust code.")]
fmt:
    cargo fmt --all

[group('lint')]
[doc("Check formatting without writing (CI gate).")]
fmt-check:
    cargo fmt --all -- --check

[group('lint')]
[doc("Clippy as a gate: every diagnostic fails except the budgeted lints, ratcheted per file against clippy-warning-budget.json (ADR 0038).")]
clippy *ARGS:
    cargo run -q -p er-lint-gate -- {{ARGS}}

[group('lint')]
[doc("Shrink the clippy budget after fixing budgeted warnings.")]
clippy-prune:
    cargo run -q -p er-lint-gate -- --prune

[group('lint')]
[doc("Accept new budgeted warnings into clippy-warning-budget.json (the diff is reviewed).")]
clippy-accept:
    cargo run -q -p er-lint-gate -- --accept-warnings

[group('lint')]
[doc("Type-check the workspace without producing binaries.")]
check:
    cargo check --all-targets

[group('lint')]
[doc("Type-check the desktop frontend (svelte-check).")]
check-ui:
    cd desktop-ui && bun run check

[group('lint')]
[doc("ESLint gate for the desktop frontend: new errors and warnings fail, and a fixed baselined violation fails until pruned (ADR 0038).")]
lint-ui:
    cd desktop-ui && bun run lint

[group('lint')]
[doc("Shrink the frontend lint baselines after fixing baselined violations.")]
lint-ui-prune:
    cd desktop-ui && bun run lint:prune

[group('lint')]
[doc("Verify agent-facing docs cite files, links and ADRs that still exist.")]
docs-check:
    ./scripts/docs-check.sh

[group('lint')]
[doc("Reject inline comments that cite a change, a review finding, a plan step or a tracker number.")]
comments-check:
    ./scripts/comments-check.sh

[group('lint')]
[doc("Ratchet comment lines per file against comment-budget.json (ADR 0076).")]
comment-gate:
    cargo run -q -p er-lint-gate --bin er-comment-gate

[group('lint')]
[doc("Shrink the comment budget after deleting comments.")]
comment-gate-prune:
    cargo run -q -p er-lint-gate --bin er-comment-gate -- --prune

[group('lint')]
[doc("Rewrite the comment budget to the current counts, growth included (renames; the diff is reviewed).")]
comment-gate-accept:
    cargo run -q -p er-lint-gate --bin er-comment-gate -- --accept

[group('lint')]
[doc("Comment lines per file, most first: where /delete-comments should go next.")]
comment-report:
    cargo run -q -p er-lint-gate --bin er-comment-gate -- --report

[group('lint')]
[doc("Write the TypeScript for the wire types (er-protocol) and the lib/types.ts barrel into desktop-ui.")]
protocol-gen:
    cargo run -q -p er-protocol --bin protocol-gen -- desktop-ui/src/lib/protocol/generated desktop-ui/src/lib/types.ts

[group('lint')]
[doc("Fail when the committed TypeScript or its barrel differs from a fresh export of the wire types.")]
protocol-check:
    ./scripts/protocol-check.sh

[group('lint')]
[doc("Fail when an atomic write builds a fixed temporary name instead of the shared helper.")]
atomic-tmp-check:
    ./scripts/atomic-tmp-check.sh

[group('lint')]
[doc("All static checks: rustfmt, clippy, the frontend type-check and lint gate, and the citation checks.")]
lint: fmt-check clippy check-ui lint-ui docs-check comments-check comment-gate atomic-tmp-check

[group('ci')]
[doc("Mirror the GitHub CI gate, plus the checks CI does not run.")]
ci: fmt-check clippy lint-ui docs-check comments-check comment-gate atomic-tmp-check protocol-check test build-service-headless check-desktop

[group('ci')]
[doc("Check the service in its own graph, with no Tauri system deps, the way CI does.")]
build-service-headless:
    cargo check -p er-service --all-targets

[group('ci')]
[doc("Check the desktop and the TUI each in its own graph, tests included.")]
check-desktop:
    cargo check -p er-desktop --all-targets
    cargo check -p er-tui --all-targets

[group('ci')]
[doc("Fast local pre-commit gate: format the tree, clippy, then the tests.")]
verify: fmt clippy test
# ADR 0082

[group('quality')]
[doc("Mutation-test er-core and er-store, or the crates named (`just mutants er-agent`). Only the default run stamps quality/mutants-last-run.txt.")]
mutants *CRATES:
    @command -v cargo-mutants >/dev/null || { echo "missing cargo-mutants — install with: cargo binstall cargo-mutants"; exit 1; }
    @crates="{{CRATES}}"; stamp=0; if [ -z "$crates" ]; then crates="er-core er-store"; stamp=1; fi; pkgs=""; for c in $crates; do pkgs="$pkgs -p $c"; done; if cargo mutants $pkgs; then rc=0; else rc=$?; fi; if [ $stamp -eq 0 ]; then echo "Did not record a run date: only the default run (er-core, er-store) is recorded."; elif [ $rc -eq 0 ] || [ $rc -eq 2 ]; then mkdir -p quality; date +%F > quality/mutants-last-run.txt; echo "Recorded last run in quality/mutants-last-run.txt"; else echo "Did not record a run date: cargo-mutants exited $rc (only 0 = all caught and 2 = survivors are completed runs)."; fi; echo "HTML report: mutants.out/mutants.html"; exit $rc

[group('quality')]
[doc("Show the age of the last mutation run; exit 1 when stale (default 30 days).")]
mutants-stale *N:
    @scripts/mutants-stale.sh {{N}}

[group('maint')]
[doc("Reclaim disk from bloated cargo target dirs. `just gc --force` also prunes target/desktop.")]
gc *ARGS:
    ./scripts/cargo-gc.sh {{ARGS}}

[group('maint')]
[doc("Remove all cargo build artifacts (target/, target/tui, target/desktop).")]
clean:
    cargo clean
    rm -rf target/tui target/desktop

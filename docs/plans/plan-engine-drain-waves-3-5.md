# Engine drain, waves 3 to 5

The plan of record for finishing ADR 0102's drain after wave 2. It was written on 2026-12-05 from two planner proposals (claude-opus, deepseek) merged by claude-fable, against `goal/engine-drain-wave2` at 22052a53c. The Vercel Board holds the working state; this file holds the plan and the decisions behind it. When this file and the code disagree, the code wins.

## Words used here

- **Goal branch**: a `goal/<name>` branch that collects the task PRs of one body of work and merges into `staging` in one PR (ADR 0103). A Feature Board project's parent task and a drain wave each have one.
- **Wave**: one goal branch of the drain, `goal/engine-drain-wave<N>` (the last is `goal/engine-drain-end`).
- **Step**: one task in a wave, numbered `<wave>.<n>`, built as one PR into the wave's goal branch.
- **Sink**: moving code down from er-engine to er-core, er-store, er-agent or an adapter. The engine keeps a re-export.
- **Lift**: moving code up from er-engine to er-service (or a front end). It needs zero engine callers left.
- **Import budget**: the production count of er-service-to-er-engine references. A step reports it before and after, and it only falls.

## Decisions

Owner (Vilfred, 2026-12-05):

- The four test fixes (B1 to B4) go to staging only. B5 goes to the wave 2 goal branch.
- B1 logs `create_dir_all` errors and does not return them, so no public signature changes.
- config.toml bytes go through er-store, with the format unchanged (3.9).
- er-tui gets disk exceptions in `architecture.json` for `dir_browse` and `release_install` (3.10).
- `PrOverviewData` and the four app record kinds move to er-core, with stored bytes unchanged (3.4).

Advisor:

- A1: typed per-kind store code goes to er-store.
- A2: run-input files go through er-store's scratch API.
- A3: `card_job` goes to er-agent.
- A4: one-port helpers go to their adapters.

Still open: which crates the CRAP and mutants jobs target after 5.3.

## Agreed by both proposals (settled)

- Sinks before lifts (ADR 0102), with the import budget reported in every step.
- `AiState`, `ai/comments`, `ai/review_flow`, `task_target`, `file_rows`, the `review_export` renderer and the tab identity types go to er-core.
- `watch` goes to er-service behind its `watch` feature (er-desktop uses it in production, `src/watcher.rs`).
- `help`, `dir_browse`, `release_install` go to er-tui; each has one front end (one `front_end::` user, no engine caller).
- The disk allow-list lands after the crate is deleted; the 34-entry `sidecar-fs-deny` list is not its seed.
- D4's view splits are out of this goal.
- No `KIND`, `VERSION`, template or serde change is planned; one found in a step stops it for the owner.

## Where they differ, and the pick

| Question | Pick | Why (checked) |
|---|---|---|
| Two waves or three | Three (opus): sink, lift, delete | With W9 held, the lifts are a wave of their own. |
| Per-kind `ai` load/save | er-store (opus) | `loader.rs` is called by `sidecar_upload`, `arena/orchestrator`, `ai/tab_ai`, `ai/diagrams` and `tab_identity`; `finding_cleanup` by `ai/finding_responses`. An engine caller cannot reach er-service, so only a sink compiles. This also settles the design's open item: `loader.rs` goes to er-store, and W9a stops being a lift. |
| config.toml | Bytes API in er-store, parsing lifts to er-service (deepseek, the design) | The W9 clusters call no `config::load_*` or `save_*` (grep: only `ai/prepared_diff.rs`, `config/agents.rs`, `config/risk_rules.rs` do). Opus's reason for putting `toml` in er-store does not hold. |
| `jobs`, `card_job`, `card_ai_context` | er-agent (opus) | After W5 and W8 they need only er-agent and er-core. |
| `checkout`, `git/diff.rs`, `gh_stack`, `github.rs` functions | Adapters (opus) | Each is a function over one adapter's own port. |
| `highlight` | er-tui (opus) | er-desktop builds er-service without the `highlight` feature and has no `front_end::highlight` user. |
| `preview_key` | er-service (opus) | It reads disk and takes `&dyn Git`; deepseek's er-core is wrong. |
| `tab_key` | er-service | `TabKey::next` holds a process-global counter; no engine module uses it. |
| TUI-only moves | Wave 3 (deepseek) | No engine caller, so they lower the count at once. |
| Shim deletion as a step | No (opus) | Repointing engine callers that are about to move is churn; shims go with their last caller. |
| Front ends' adapter dev-dependencies | Removed (deepseek) | The brief asks for the exemption to go. |

## Caught by one proposal

- Opus: W9 cannot lift while its clusters use unsunk modules (confirmed: W9c makes 59 `ai`, 39 `storage`, 26 `store_registry` references, test modules included); `agent_spawn.rs` `TEST_SUPPORT_FILES` reads engine paths; `navigation.test.ts:8` reads the engine fixture; the `headless_graph` `LEAKS` entries; three of the bugs are absent from main.
- Deepseek: W4 was already merged; `crates/er-tui/tests/manifest.rs` asserts on the er-engine dependency; `help.rs`'s header claims two front ends; the deny list is stale.

## Found while checking (in neither)

1. `PersistedPrOpenFile` stores `er_github::PrOverviewData` (with `CiCheck`, `ReviewerStatus`). Those three sink to er-core first, or the kind cannot.
2. `TabIdentity` has five inherent methods taking `&dyn Git`. They cannot follow the type into er-core; they become free functions and their call sites change.
3. `copy_text`'s `Copied` and `Built` are named by er-service's `front_end::copy_text`, and `navigation` is pinned to the desktop's TypeScript port by a shared fixture. Both go to er-core, not er-tui.
4. `just test` runs er-engine, er-tui, er-git, er-github, er-store, er-protocol only. Tests that sink to er-core, er-agent or er-service leave the local gate (CI runs `cargo test` whole).
5. `flow_depths…` fails because the test names `/bin/true`, which macOS lacks (`/usr/bin/true` only). Agent CLIs are unrelated; Linux CI passes.
6. The er-mcp failure was introduced by W7 (#935): five call sites in `er-mcp/src/server.rs` now read `ports.git` and `ports.github`.
7. Three test files hold the partial `@tauri-apps/api/core` mock; `exportOptions.svelte.test.ts` already spreads the real module.
8. er-engine cannot be on crates.io: its manifest has path-only dependencies. Deepseek's owner question 9 is closed.

## Rules for every step

- `L` below is `~/.claude/scripts/locked.sh <worktree>`. Every step also runs `L just engine-drain`, `L just clippy`, `L just comment-gate`, `L cargo test -p er-mcp --test contract`, and reports the import budget before and after.
- A sink keeps an engine re-export. A lift needs zero engine callers. `just engine-drain-prune` after a file goes; the list is never hand-edited.
- A moved type keeps its schema descriptions as `#[schemars(description)]` attributes.

## Wave 2 tail (lead's decision)

W5, narrowed W6, W8, the import budget, then B5 below. W9 is held. Wave 2 leaves 127 engine files: 129 less `agent_runtime.rs` and `ai/prompts.rs` (W5's branch keeps `config/flow_models.rs`; narrowed W6 removes none).

## Wave 3: `goal/engine-drain-wave3`, sinks, one PR into staging

**3.1 Local gate covers the destination crates.** Well-scoped, deepseek-flash. Add er-core, er-agent, er-service and er-mcp to `just test`. Files: `justfile`. Check: `L just test`. Waits: wave 2 in staging. Attack: the list equals the workspace less er-desktop and the tools.

**3.2 `ai` pure rules to er-core.** Open-ended, claude-opus; split `AiState` from the rest if large. `AiState` and its companions, `project_visible_findings`, `finding_key`, `compute_diff_hash`, `agent_label_for_id`, `diagram_kind_label`, `ai/comments`, `ai/review_flow`, the pure types of `arbiter` and `experts`. Also adds the empty er-core files and `mod` lines 3.3 and 3.4 need. Files: `ai/{review,comments,review_flow,arbiter,experts,diagrams}.rs`, er-core. Check: `L cargo test -p er-core -p er-engine -p er-service -p er-tui`. Waits: wave 2. Attack: no method that reads the store crossed; hash input bytes identical; `AiState` stays `Send + Sync + Clone`.

**3.3 Identity, view and text rules to er-core.** Well-scoped, claude-sonnet. `task_target`; `DiffMode`, `ReviewBucket`, `ResolvedTab`, `TabIdentity` with its pure methods; `file_rows`; `review_export`; `navigation`; `copy_text`. The five Git-taking methods stay in the engine as free functions. Files: those six engine files, er-core. Check: as 3.2 plus `L just check-desktop`. Waits: 3.2. Attack: only those five call shapes changed; no `ErRoot` or path in core; `er::core_io` passes.

**3.4a GitHub overview data to er-core.** Well-scoped, claude-sonnet. `PrOverviewData`, `CiCheck`, `ReviewerStatus`, re-exported by er-github. Files: `crates/er-github/src/overview.rs`, er-core. Check: `L cargo test -p er-core -p er-github -p er-engine -p er-service`. Waits: 3.2, 3.6. Attack: serde attributes unchanged (**owner decision** if not).

**3.4b App record kinds to er-core.** Well-scoped, claude-sonnet. `ProjectsFile`, `TabsFile` with `TabDescriptor` and `TabKind`, `PersistedPrOpenFile` with its hand-written schema and the `pr_open_entry` types, `CheckCache` with `LatestRelease`; engine keeps re-exports and `register` calls. Files: `projects_pins.rs`, `tabs_record.rs`, `pr_open_cache.rs`, `pr_open_entry.rs`, `release_update.rs` (types only), er-core. Check: `L cargo test -p er-core -p er-engine -p er-service -p er-tui`, `L just check-desktop`. Waits: 3.3, 3.4a. Attack: `pr-open-cache.json`, `tabs.json`, `projects.json` and `update-check.json` written at the base read back after the move (fixture test); `expected_kinds` unchanged; which private fields became public. Stored format: **owner decision** on any change.

**3.5 Agent leaves to er-agent.** Well-scoped, claude-sonnet. `jobs`, `card_job`, `card_ai_context`. Files: those, er-agent. Check: `L cargo test -p er-agent -p er-engine -p er-service`. Waits: wave 2. Attack: er-agent gains no er-store edge; the slot pool is still reached through `run_job` (ADR 0021); card prompt text byte-identical.

**3.6 Adapter sinks.** Well-scoped, claude-sonnet. `checkout` and `git/diff.rs` to er-git; `gh_stack`, `canonical_owner_repo_slug`, `gh_pr_prod_diff_stats` to er-github. Files: those, the two adapters. Check: `L cargo test -p er-git -p er-github -p er-engine -p er-service`. Waits: wave 2. Attack: er-git gains no er-github edge; `gh stack` argv byte-identical.

**3.7 Typed store code to er-store.** Open-ended, claude-opus, three PRs: findings kinds; the other kinds; `loader` with the three cleanup modules. Files: `ai/{annotation_store,arbiter,checklist_store,diagrams,experts,professor,triage,panel_run,accepted_findings,promotions,ui_annotations,workflow_record,scoped_overlay,finding_responses,tab_refresh,review,loader,review_cleanup,finding_cleanup,annotation_cleanup}.rs` (store halves), er-store, the `sidecar-fs-deny` lines. Check: `L cargo test -p er-store -p er-engine -p er-service`, and the suites under a temp HOME with `v1/app` absent after. Waits: 3.2 and advisor A1. Attack: error strings and lock order (ADR 0057) unchanged; er-store gains no er-git or er-agent edge; `diagrams`' `er_agent::decode` half stayed behind.

**3.8 Run-input files.** Open-ended, claude-opus. Rendering in `ai/{prepared_diff,change_facts,review_md}` to er-core; their writes, `ai/mtime` and `ai/overlay_files` through er-store's scratch API (ADR 0099). The config-loading wrapper and `review_md`'s Git read stay. Files: those five, er-store `scratch.rs`, er-core. Check: as 3.7. Waits: 3.7 and advisor A2. Attack: `diff-tmp` and `diff-annotated` bytes identical; the marker check still serialises two writers; a scratch write cannot name an artifact.

**3.9 config.toml bytes behind er-store.** Open-ended, claude-opus. **Owner decision**, format and ADR 0005 home unchanged. A bytes read and write for the config home; engine load, save and backups call it. Files: `config/{mod,agents}.rs`, er-store. Check: `L cargo test -p er-store -p er-engine -p er-service`, `L just check-desktop`. Waits: 3.8, the owner's yes. Attack: round trip byte-identical; no reload path over live config; er-store gains no `toml`.

**3.10 TUI-only code to er-tui.** Open-ended, claude-opus. `help`, `highlight` (with `syntect`, `two-face`), `dir_browse`, `release_install`; er-service drops its `highlight` feature. Files: those four, er-tui, `front_end.rs`, `architecture.json` (**owner decision**: a disk exception for `dir_browse` and for `release_install`), `headless_graph.rs`. Check: `L cargo test -p er-tui -p er-service -p er-lint-gate`, `L just build-service-headless`. Waits: wave 2. Attack: TUI goldens unchanged; `help.rs`'s header corrected.

Order: 3.1, 3.2, 3.5, 3.6, 3.10 together; then 3.3; then 3.4a; then 3.4b and 3.7; then 3.8; then 3.9.

## Wave 4: `goal/engine-drain-wave4`, lifts, one PR into staging

**4.0 Prepare er-service.** Well-scoped, claude-sonnet. Split `front_end.rs` into one file per submodule (paths unchanged) and add the empty `mod` files 4.1-4.6 fill, so the lifts share no file. Check: `L cargo test -p er-service -p er-tui`, `L just check-desktop`. Waits: wave 3.

**4.1 The agent-job cluster (W9b).** Open-ended, claude-opus. `agent_log`, `agent_prompt`, `shell_command`, `stage_job`, `job_staging`, `job_commit`, `job_merge`, `sidecar_upload`. Check: `L cargo test -p er-service -p er-engine`, `L just build-service-headless`. Waits: 4.0. Attack: the budget falls; cancel and orphan tests moved whole.

**4.2 The review-flow cluster (W9c).** Open-ended, claude-opus. `review_flow_driver/**`, `arena/**`, `ai/flow_providers`, `dev_log`, `env_path`. `ports` stays until 4.6. Check: as 4.1 plus `L just check-desktop`. Waits: 4.0. Attack: as 4.1; B2's fix moved with the file.

**4.3 Service use cases.** Well-scoped per batch, claude-sonnet, two PRs. `diff_fetch`, `diff_load`, `sync`, `github_post`, `github_post_session`, `remote_pr_open_cache`, `history`; then `annotations`, `preview_key`, `preview_read`, `workflow_recovery`, `model_discovery`, `ai/{tab_ai,promote}`, the decode half of `ai/diagrams`, the wrappers 3.8 left. Files: those, the `comment-boundary` list. Check: `L cargo test -p er-service -p er-lint-gate -p er-tui`, `L just check-desktop`. Waits: 4.0. Attack: `NO_PR_FOR_COMMENT` text unchanged; post reconciliation tests moved whole.

**4.4 App records and startup.** Well-scoped, deepseek-flash. Functions of `session_store`, `tabs_record`, `projects_pins`, `pr_open_cache`, `release_update`, plus `first_launch` and `tab_key`, to er-service; `legacy_projects` to er-store; kind registration to the er-service composition. Check: `L cargo test -p er-service -p er-store -p er-tui`, `L just check-desktop`, the temp-HOME check. Waits: 4.0. Attack: `expected_kinds` unchanged; `register_engine_kinds` empty; first-launch markers are still no kinds.

**4.5 Config remainder.** Open-ended, claude-opus. Load, save, backups, banners and `config/{agents,inbox,risk_rules,file_kinds,flow_models,desktop_settings,hub_edits,provider_view,risk_settings,settings,settings_coverage}.rs` to er-service. Check: `L cargo test -p er-service -p er-agent -p er-tui`, `L just check-desktop`. Waits: 4.1-4.3. Attack: byte round trip; settings field lists unchanged on the wire.

**4.6 Last code out.** Open-ended, claude-opus. The Git-taking bucket and slug functions (`tab_identity`, `storage.rs`, `paths.rs`), `ports`, `watch`; every `er_engine::` gone from er-service production code. Check: `L cargo test -p er-service -p er-tui`, `L just check-desktop`, `L just build-service-headless`. Waits: 4.1-4.5. Attack: paths byte-identical; the mkdir precedes handing an agent its directory; budget is 0.

Order: 4.0; then 4.1, 4.2, 4.3, 4.4 together; then 4.5; then 4.6.

## Wave 5: `goal/engine-drain-end`, one PR into staging

**5.1 Test imports, one PR per crate.** Well-scoped, deepseek-flash. er-mcp (11 references), er-desktop (327), er-tui (358), er-service: `er_engine::` in tests goes to `er_service::test_support` or the owning crate; er-engine leaves each manifest; `er-tui/tests/manifest.rs` rewritten. Check: `L cargo test -p <crate>`, `L just test-desktop`. Waits: wave 4. Attack: diff the imports, since a wrong owner still compiles; no test dropped or weakened.

**5.2 Rehome engine tests.** Well-scoped, claude-sonnet. The ten `crates/er-engine/tests/*.rs` files, the golden and the navigation fixture (to er-core; `navigation.test.ts:8` repointed). Check: `L cargo test -p <target>`, `L just test-ui`. Waits: wave 4. Attack: every moved test named in the PR.

**5.3 Delete the crate.** Open-ended, claude-opus. Workspace member; `architecture.json` part and Transitional layer; `er-engine-files.txt`, `engine_drain.rs`, its bin and recipes; the budget; `agent_spawn.rs` `TEST_SUPPORT_FILES`; `ci.yml` 168, 191-198, 249-256; `justfile` test, headless, coverage, CRAP, mutants; `docs-check.sh` 18-20 and 24; `LEAKS`. Check: `L just ci`, `L just docs-check`, and `git grep -l 'er-engine\|er_engine'` outside ADRs, epics, plans and release notes comes back empty. Waits: 5.1, 5.2.

**5.4 Front ends name no adapter.** Open-ended, claude-opus. Remove the `kind == Some("dev")` exemption in `front_end_deps.rs` and the er-git, er-store, er-agent, er-github dev-dependencies of er-tui and er-desktop. Check: `L cargo test -p er-tui -p er-lint-gate`, `L just test-desktop`. Waits: 5.3.

**5.5 Disk allow-list.** Open-ended, claude-opus, with an ADR. Replaces `sidecar-fs-deny`; seeded from the finder's own output; shrink-only and stale-checked. Check: `L cargo test -p er-lint-gate`, `L just clippy`, `L just docs-check`. Waits: 5.3. Attack: a new `std::fs` in er-service fails.

**5.6 Docs.** Well-scoped, deepseek-flash. ADR 0098 and 0102 notes, `CLAUDE.md` files, `DEVELOPMENT.md`, `CONTEXT.md`, `AGENTS.md`. Check: `L just docs-check`. Waits: 5.3. Attack: no inventory table returns.

## Bug fixes, outside the waves

None of the five exists on main in the form listed.

| Bug | main | release/v1.0.0 | staging | goal | Target |
|---|---|---|---|---|---|
| B1 dropped `create_dir_all` errors | no: `storage.rs:122,180,196` test `is_err()` and return `ErRoot::RepoLocal("")` | `storage.rs:315,372,387` | `storage.rs:306,363,378` | `er-store/src/layout.rs:97,129,139` | staging, after wave 2 merges |
| B2 `flow_depths…` | no: same name, another body using `/bin/sh` (read, not run) | `review_flow_driver/mod.rs:1521` | `:1505` | `:1526` | staging |
| B3 two er-desktop tests | files absent | present | present | present | staging |
| B4 `transformCallback`, 19 files | unverified (one partial mock) | three partial mocks | same | same | staging; main only if `L just test-ui` fails there |
| B5 er-mcp `mcp_writes_only_through_headless_functions` | file absent | passes (no port field read) | same | fails since #935 | `goal/engine-drain-wave2`, before #938 merges |

- B1: report the error. Check: a test with a planted unwritable root, failing before and passing after. Returning `Err` changes `resolve_managed_root_*` signatures (**owner decision**, public API).
- B2: `/bin/sh` at `mod.rs:1526`. Check: `L cargo test -p er-engine flow_depths` on macOS.
- B3: canonicalize both sides at `ui_annotation_write_tests.rs:237`; `-c commit.gpgsign=false` in the `git` helper at `diff_resource_tests.rs:225`. Check: `L just test-desktop`.
- B4: spread the real module in `prDescription.test.ts`, `tabCommands.test.ts`, `stores/keyboard.test.ts`. Check: `L just test-ui`.
- B5: er-service `headless` wraps `gh_pr_prod_diff_stats`, `prepare_review_kit` and `upload_pr_artifacts` over `&Ports`; er-mcp passes `&ports`. Check: `L cargo test -p er-mcp --test ports`.

## Risks

- 3.7 is the least sure: about 20 files, rules interleaved with IO, and it rests on A1.
- 3.8 sits between ADR 0098 (run staging in er-agent) and ADR 0099 (scratch through the store).
- 5.1 moves about 700 references that compile under either owner.
- My caller counts come from path greps; they miss glob imports and `super::`. Each step re-reads its callers.
- W5, W6 and W8 are unmerged; 3.9 and 4.5 are the steps most exposed to W5.

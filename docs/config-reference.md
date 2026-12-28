# Configuration Reference

`ErConfig` is global-only and shared by every repo. It is stored as two files: `config.toml`, and `<storage_root>/agents.toml` beside it for the `[agent]` and `[ai_hub]` tables. Settings apply live and auto-persist, so there is no unsaved-settings state to lose. A repo-local `.er-config.toml` was removed outright and must not come back — it permanently shadowed global theme saves. See `docs/adr/0005-global-only-config.md`.

## Where the file lives

| Location | Path |
|---|---|
| Live config | `<storage_root>/config.toml` |
| Agent and provider settings | `<storage_root>/agents.toml`, in the same directory as `config.toml` |
| macOS | `~/Library/Application Support/easy-review/v1/` |

`storage_root` is `$ER_STORAGE_ROOT` as given, or `dirs::data_dir()/easy-review/v1` — the same root that holds review sidecars (`crates/er-store/src/root.rs`). Data from an older version stays beside it under `easy-review/` and is not read (ADR 0003).

| Variable | Effect |
|---|---|
| `ER_STORAGE_ROOT` | Replaces the storage root outright; no `v1` is appended. Config and review sidecars both move with it; tests use it to write under a temp dir. |
| `ER_CONFIG_PATH` | Replaces the config path outright — a full file path, not a directory. |

An old `~/.config/er/config.toml` (`$XDG_CONFIG_HOME/er/config.toml`) is not read.

`[agent]` or `[ai_hub]` tables found in `config.toml` are moved to `<storage_root>/agents.toml` on load; once `<storage_root>/agents.toml` exists, it wins and the copies in `config.toml` are dropped. `config.toml.example` and `agents.toml.example` in the repo show both files.

**A config that will not parse** is copied to `config.toml.invalid` beside it, and built-in defaults are used.

## Live editing

- **TUI:** `,` opens the config hub (General and Terminal tabs). An edit applies immediately and persists on the spot; a failed save reverts the config to the last good snapshot and notifies, so `Esc` is always a clean close.
- **Desktop:** the Settings panel edits the same struct and persists through the same `save_config`. The desktop diff view keeps its own split and wrap state in `localStorage` (`er.diffViewMode`, `er.wrapLines`), and no frontend code reads the snapshot's `display` block — so `display.split_diff` and `display.wrap_lines` move the TUI only.

## All options

Every section below is in `config.toml` unless it says `<storage_root>/agents.toml`.

### `[features]`

Mode toggles. All default to `true`.

| Key | Effect |
|---|---|
| `view_branch` | Branch diff mode |
| `view_unstaged` | Unstaged diff mode |
| `view_staged` | Staged diff mode |
| `view_history` | Commit history mode |
| `view_conflicts` | Merge-conflict mode (tab appears only while a merge is active) |
| `view_hidden` | Hidden/watched files mode (tab appears when `[watched]` paths exist) |
| `view_tour` | Guided tour mode (tab appears when a tour exists for the branch — it may be the other view bucket's, reused on a matching diff hash) |
| `arena` | Multi-round review arena (desktop) |
| `model_discovery` | Query provider `models_command` CLIs and merge the discovered models into the pickers |

History, Conflicts and Hidden are also dropped in a read-only PR view, whatever these flags say.

### `[display]`

TUI rendering, plus `theme`, which both front ends share (`docs/adr/0030-shared-theme-tokens.md`).

| Key | Default | Meaning |
|---|---|---|
| `theme` | `"graphite"` | `graphite`, `slate`, `midnight`, `ember`, `paper`, `daylight`, `contrast-dark`, `contrast-light`. Retired names still resolve through aliases. |
| `tab_width` | `4` | Spaces per tab (1–16) |
| `line_numbers` | `true` | Line numbers in the diff view |
| `wrap_lines` | `false` | Wrap long lines instead of scrolling horizontally |
| `split_diff` | `false` | Side-by-side diff |
| `auto_context_threshold` | `100` | Auto-pick unified context per file by size tier; `0` disables |

### `[hints]`

Bottom-bar key hint groups: `navigation`, `comments`, `staging` (default `true`); `verbose` (default `false`).

### `[watched]`

Git-ignored paths to show alongside tracked changes.

| Key | Default | Meaning |
|---|---|---|
| `paths` | `[]` | Glob patterns, e.g. `[".work/**/*", ".er/**/*"]` |
| `diff_mode` | `"content"` | `content` shows the file; `snapshot` diffs it against a saved baseline |

Watched files should be in `.gitignore`; `er` warns when they are not.

### `[agent]` (in agents.toml)

The fallback used whenever `[ai_hub]` has no providers.

| Key | Default |
|---|---|
| `command` | `"claude"` |
| `args` | `["--print", "--output-format", "stream-json", "-p", "{prompt}"]` |
| `model` | empty |

`{prompt}` marks where the prompt goes; when no argument holds it, the prompt goes last. For Claude, Codex and OpenCode, er takes that argument out and writes the prompt to the CLI's stdin, so other users of the machine cannot read it in the process list. Cursor and custom commands receive it as an argument, which any user of the machine can read; `family` on a provider makes er treat a custom command as one of the known CLIs (ADR 0144).

### `[summary]`

Diff summary / changelog generation: `command` (defaults to `agent.command`), `args` (`{diff}` is replaced with the raw diff), `push_to_pr` (default `false` — push the summary to the GitHub PR body).

### `[commands]`

Shell strings run via `sh -c` for hub actions: `test`, `lint`, `typecheck`, `security` — each optional. Placeholders: `{base}`, `{branch}`, `{repo}`, `{output}` (default output path, e.g. the managed `{er_dir}/summary.md`). The values reach the shell as positional parameters, `$1` to `$4` in that order, and are never pasted into the command text. Write a placeholder bare or inside either kind of quotes. A template's own `$1` to `$4` therefore hold er's values. The summary is built in: Generate summary runs an agent job, and a `summary` key here is no longer read.

### `[packages]`

Per-package command overrides for mono-repos. Each key is a package id carrying `label`, `test`, `lint`, `typecheck`, `security`. Packages get their own section in the Verify hub, each disabled until it has at least one command.

### `[inbox]`

Desktop sidebar inbox and OS notifications: `show` and `notify`, each a table of kind → bool, all defaulting to `true`. Kinds: `review_requested` (also accepts the stored alias `review_rerequested`), `pr_review_approved`, `pr_review_changes_requested`, `pr_review_received`, `pr_comment`, `pr_comment_reply`, `mention`, `ci_failed`, `pr_merged`, `pr_closed`, `github_refresh_failed`, `ai_review_done`, `ai_review_failed`, `ai_triage_done`, `ai_triage_failed`. An unrecognized kind stays visible and never notifies.

### `[ai_hub]` (in agents.toml)

Provider and model presets for every AI Hub action — review, triage, tours, experts, Professor, validation, questions, summary, card AI.

Top-level keys: `default_provider`, `default_model`, `default_effort` (optional), `max_concurrent_reviews`, `removed_catalog_providers`.

```toml
[ai_hub]
default_provider = "claude"
default_model = "sonnet-5.5"
default_effort = "high"        # omit, or pick Auto in the UI, for the provider default
max_concurrent_reviews = 3     # background reviews + arena reviewers

[ai_hub.providers.claude]
label = "Claude"
command = "claude"
args = ["--print", "-p", "{prompt}"]
family = "claude"              # optional: adopt another family's arg conventions
models_command = []            # optional: CLI that lists model ids, e.g. ["agent", "--list-models"]

[[ai_hub.providers.claude.models]]
id = "sonnet-5.5"              # required
label = "Sonnet 5.5"
args = ["--model", "claude-sonnet-5-5"]
effort_levels = ["low", "medium", "high", "xhigh", "max"]
```

Provider keys: `label`, `command`, `args`, `family`, `models_command`, `models`, `removed_catalog_models`.
Model keys: `id` (required), `label`, `description`, `args`, `effort_levels`, `edited`, and the optional `cost_per_1k_in`, `cost_per_1k_out`, `avg_latency_ms` used for arena cost estimates.

Rules:

- A built-in catalog — claude, codex, cursor, opencode — owns its preset models. Each load builds them from the catalog, so a release's model changes reach every config, and saving never writes them back. A preset you save from Settings is marked `edited = true` and kept as you wrote it. Your own models are listed first, then the presets in catalog order. Models found by `models_command` discovery are never persisted. See ADR 0042.
- Deleting a catalog provider or model in the UI records its id in `removed_catalog_providers` / `removed_catalog_models`, which is what stops the catalog re-adding it.
- With no providers configured, `[ai_hub]` is inert and every action falls back to `[agent]`.
- Provider `args` are the shared base for that CLI; model `args` are appended after them. OpenCode is the exception: its model and effort flags are inserted **before** `{prompt}`, which is a trailing positional argument there.
- `effort_levels` is authoritative per model — support is never inferred from a model id. `Auto` omits the override; otherwise Claude receives `--effort <level>`, Codex `-c model_reasoning_effort=<level>`, OpenCode `--variant <level>`.
- Triage forces low effort regardless of `default_effort`. A model chosen for a single run overrides the default for that run only.
- Claude, Codex and Cursor Agent spawns that write sidecars receive the active review bucket as `--add-dir`, never the storage root, and Codex treats it as writable under `workspace-write`. Custom provider commands are never given unknown CLI flags.
- OpenCode runs as `opencode run --auto` with an `OPENCODE_PERMISSION` env object (bare permission JSON; no `--add-dir`) denying every `external_directory` path but the active bucket. Card AI keeps `--auto` with a read-only permission object instead.
- `max_concurrent_reviews` bounds the background review queue and arena reviewer rounds (default 3; the pickers offer 1–6 in the TUI and 1–16 in the desktop). Every review-agent spawn goes through the slot pool; a path that spawns something else does not. See `docs/adr/0021-agent-concurrency.md`.

### `[risk.<repo>]` and `[user_risk]`

Risk rules: a path, glob or file type mapped to a tier, `high`, `med`, `low` or `ai`. `[risk.<repo>]` holds one repo's rules and `[user_risk]` your own for every repo. A rule may carry a label, and each table may set `default`. Precedence is in `docs/adr/0048-risk-rules-merge-importance.md`; rules an agent generates are stored apart from the config (`docs/adr/0064-importance-is-a-risk-rules-artifact.md`).

```toml
[risk.ledger]
"db/**" = { tier = "high", label = "Migrations" }
"*.md"  = "low"
```

`<repo>` here and in the two sections below is the remote's repo name, slugified.

### `[file_kinds.<repo>]`

Overrides of a file's detected kind, path pattern to kind, with the same matching as the risk rules.

### `[people_needed.<repo>]`

`trusted_authors` (a list) and `always_human` (a table of glob to `"one"` or `"two"`), which feed the People needed label (`docs/adr/0109-people-needed-is-a-display-label.md`). It has no Settings form.

### `[repo_setup]`

Which changes make Repo Home suggest running setup again (`docs/adr/0159-setup-writes-knowledge-and-the-map-records-its-run-and-a-run-can-be-undone.md`). All default to `true`, and the section is written only when one is off.

| Key | Offer |
|---|---|
| `suggest_on_instruction_files` | Instruction files changed on the default branch |
| `suggest_on_out_of_date_docs` | A default-branch move left a knowledge doc out of date |
| `suggest_on_flagged_docs` | A review proposed a change to a knowledge doc |

## Review sidecars

Sidecars live in managed storage, never in the repo under review: `<storage_root>/repos/<repo_slug>/branches/<branch_slug>/view-buckets/<bucket>/`, with the PR bucket kept separate at `<storage_root>/repos/<owner_repo_slug>/prs/pr-<N>/`. Repo and branch folders are `<readable, at most 80 bytes>-<8 hex of a SHA-256>`, so two names that slugify alike stay apart. The TUI and the desktop resolve the same path for the same branch. See `docs/adr/0003-managed-review-storage.md`; the split per view bucket is `docs/adr/0004-per-view-artifact-scoping.md`.

| File | Written by |
|---|---|
| `review.json` | General review — per-file risk, summaries, findings |
| `order.json` | General review — suggested review order |
| `checklist.json` | General review — manual verification items |
| `summary.md` | General review — overall summary |
| `triage.json` | Triage — routing verdict, not findings |
| `experts/<id>.json` | One specialized expert review each |
| `professor.json` | Professor — teaching insights |
| `tour.json` | Guided tour, one per view bucket |
| `questions.json`, `notes.json`, `github-comments.json`, `reviewed`, `session.json` | the app itself (`docs/adr/0007-three-comment-stores.md`) |

A specialized expert review writes only its own `experts/<id>.json` and never overwrites the general artifacts. At load, a fresh expert sidecar (matching diff hash) merges into the in-memory review as an extra inline banner labeled per expert; the order, checklist and summary panels still require a general review run. Expert ids live in `EXPERTS` in `crates/er-core/src/experts.rs`.

Prompts are compiled into the binary — nothing reads a prompt or skill file at runtime (`docs/adr/0023-self-contained-agent-prompts.md`). `skills/REVIEW_RULES.md` and `skills/PROFESSOR_PHILOSOPHY.md` survive only as provenance for that wording.

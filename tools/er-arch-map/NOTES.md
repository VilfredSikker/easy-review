# er-arch-map: deterministic architecture extractor

Status: in-progress

`er-arch-extract.mjs` reads a git repo (plus an optional `architecture.json` model)
and writes `<repo>.er-arch.json` (format `er-arch/1`), which `er-map.html` imports.
No dependencies; Node 18+ or Bun. Same input gives the same output apart from `generatedAt`.

    node er-arch-extract.mjs <repo> -o out.er-arch.json [--model architecture.json] [--base <ref>] [--rev <commit>] [--timings]

## Who finds the patterns

The extractor writes facts only: files, categories, edges, outside systems, entries, parts, tables. er Map
(`er-map.html`) labels the patterns (layered, service layer, hub, facade, ports, tangles) in the browser
from those facts, in `patterns()` and `proposals()`.

## How er Map reads the output

A file is **unused** when nothing imports it and it is not an entry point. It is
**test-only** when only test, story or tooling code imports it. Every edge from a
categorised file (test, dev, generated, tooling) counts as non-functional. So a
wrong category on an importer makes everything it imports look test-only.

## Fixed in 2026.11.28 (from the ink-booking review)

1. Every code file a `package.json` script names is an entry point. It is also
   tooling when a runner word (node, bun, tsx, deno, …) earlier in the same command
   executes it and a word of the script name is a build step (gen, build, seed,
   lint, check, …). So `bun run supabase/seed-storage.ts` under `db:seed-storage`
   is tooling, while `tsup src/index.ts` under `build` stays product code.
2. `src/lib/server/mcp/outputs/*.ts` were not loaded by a glob. `mcp/tools/*.ts`
   imports them, and the `tools/` folder name made those importers tooling. A
   `scripts/`, `tools/`, `tooling/` or `ci/` folder now counts as tooling only
   when no `src/` folder sits above it. `import.meta.glob` is followed too
   (`./`, `../`, `/` as the Vite root, arrays, `!` negations, `{a,b}`, and since
   2026.11.29 `$lib` and tsconfig path aliases).
3. `*-fixtures.*`, `*.fixtures.*`, `*-test-utils.*` and `*.types.svelte` are
   test; `*-story-data.*` is dev. `*.types.svelte` files are type fixtures that
   svelte-check compiles and nothing renders (ink-booking's knip config lists
   them as entries), which makes them type tests. Only `.svelte`:
   `database.types.ts` is imported production code.
4. SvelteKit layout resets (`+page@.svelte`, `+page@(group).svelte`) are
   entry points.

## Added in 2026.11.28.2

- SvelteKit apps (a `svelte.config` beside `src/routes`) get one inferred part per route group, one for
  `src/routes/api`, and one per `src/lib/server` folder of 10 or more code files. The rest goes to
  `src/routes (other)` and `src/lib/server (other)`, whose draft paths list what they hold. A group's id
  ends in `-group`, so `src/routes/(auth)` and `src/routes/auth` stay apart.
- Past 28 inferred parts, the parts with the least functional code fold into "small folders" first, so tests
  and tooling fold before production folders.
- knip's `entry` globs (`knip.json`, `knip.jsonc`, package.json `"knip"`, and each workspace's) are entry points.
- `tables`: `[file, name, read | write | call | other, line, test]` for supabase-js `.from('t')` and
  `.rpc('fn')`, and a `net` edge to Supabase with the name as its symbol. Only when a package.json
  depends on `@supabase/supabase-js` or `@supabase/ssr`; when the repo has SQL, only names it creates.
  `storage.from`, `Buffer.from` and similar are skipped. er Map ignores the `tables` list.
- `change.deps` symbols are the ones whose count moved, with the delta, so a new table read shows by name.
- `change.gone` lists the dependencies `deps` cannot name, because the file or its target no longer exists in
  the head: `[from, to, kind, test, delta, symbols]` by path. An outside system only the base had is named, not given an id. A renamed file counts as the same target.

## Added in 2026.11.29

- Each edge ends with `typeRefs`: how many of its references are type-only (`import type`,
  `export type`, `{ type X }`), which the compiler erases. er Map does not read it yet, so its loop
  labels still treat type imports as runtime ones.
- Every inferred part's paths match exactly its files: a "(files)", "(other)" or "(root files)" part lists
  its folders as `dir/**` and its loose files as `dir/*.ts`, and "(small folders)" lists the parts it folded.
  The draft lists the deepest paths first, so it works as a model: the run with `--model <draft>` puts every
  file back in its part.
- `pathRefs`: `[from, to, line]`. A JS/TS file named by a path string in non-test code is an entry point,
  as a deploy script naming an Edge function is. Config files, import specifiers, globs and non-JS targets
  are skipped, so a lint config's `files:` list or a string naming a Rust file changes nothing.
- `test-data.*`, `*-test-data.*`, `*-test-helpers.*`, `*-mocks.*` and `*.mocks.*` are test support,
  except under a tooling folder (a mocks generator in `scripts/` stays tooling).

## Added in 2026.11.30

- `adrs`: `[file, title, [[event, line], …]]` for each ADR (`adr/`, `adrs/` or `decisions/` folder) that names an
  emitted event in a code span. A name in plain prose does not count.
- er Map: when a part sends commands down and gets events back, the events close no loop. With a record (an ADR that
  names every one of them, an exception in architecture.json, or a project rule) the "Commands down, events up" entry
  cites it. Without one, the pair is listed as "Loop through events", labelled Intentional, left out of the loop
  counts, and stays listed until something records it.
- er Map: a loop lists the file and lines of each back-reference (the loop entry's `sites`, and the chat `level` tool).
- er Map: each layer records whether it was declared, inferred, or added by the map for outside systems, and the
  layering entry and the chat tools report it.
- er Map: a fit, the suggestion made from it and the task made from that suggestion take "Adds N parts" from one
  function, `changeLedger`, measured from your design at that level.

## Added in 2026.11.30.2

From checking a run on easy-review release/v1.0.0 finding by finding against the code.

- Rust: a module or item gated on a cfg that only tests build (`cfg(test)`, a feature named for tests such as
  `test-support`, or `any(...)` of those) is test code, including a single gated `use`, `fn` or statement.
  `not(test)` and `any(unix, test)` stay production.
- Rust: a name used through another crate's `pub use` counts against the crate named in the path (er-tui naming
  `er_service::front_end::TabKey` depends on er-service). `reexports` keeps `[from, via, defined in, references]`. Inside
  the re-exporting crate the name still resolves to where it is defined.
- `repo`: `detached`, `pushed` and `remoteBranches` (from local refs). A detached checkout takes the name of the
  remote branch that holds its commit.
- er Map: references a declared `rules.allowed` list permits (wire types, say) do not count as reaching past the service.
- er Map: a tool part is not a door to an outside system, in the ports entry or in the gateway and writer fits.
- architecture.json: an exception may carry `path` (a glob) and then covers only references made from files it matches.
  Its `to` may name an outside system as `rules.ports` does (`disk`, `network`, `process:<name>`, `service:<name>`).
- er Map: "Send outside calls through their port" gives the ports evidence as its reason.

## Added in 2026.11.30.3

- er Map: a door an exception or project rule fully allows is on record, so it is not an extra door in the ports entry,
  the gateway fits or the single-writer fit.
- er Map: the folded "other processes" and programs named only at run time are buckets of unrelated programs, not one
  outside system, so they get no doors and no gateway.
- er Map: counts of references say "production references" while functional code only is on (the default), issue text
  gives the real number of files (the import keeps 8 per pair), and the evidence for a pair is read once even when the
  pair sits under several leaves (it was counted once per leaf).
- The extractor accepts an exception whose `to` names an outside system, and warns about a `path` that matches no file.

## Added in 2026.11.30.4

- A crate a justfile or Makefile runs from a build, lint or quality step (`clippy: cargo run -p er-lint-gate`) is tooling,
  unless another crate depends on it at run time. With `--bin`, only that binary.
- Code under `docs/` is tooling: it is run by hand or by an agent (a workflow script, a site asset), never shipped.
- A method named like a network call (`private async fetch(key)`, an interface's `fetch(keys): Promise<R>`) is not a call.
- er Map: callers that use lower parts the way the declared layers and rules allow (a service using its adapters) are not
  offered a front door.

## Added in 2026.11.30.5

- A literal same-origin URL (`fetch("/api/x")`, `fetch("?/save")`, or a name assigned one in the same file) reaches the
  app's own server, not an outside system. In a SvelteKit app it becomes an `ipc` call to the route's `+server` file or the
  page's own form actions. A URL on the line after `fetch(` counts.
- er Map: a request across the process boundary (kind `ipc`) imports nothing, so it never points up a layer, in the map
  or in the Diagram's checks.
- er Map: SDK calls to a named service (Supabase, Stripe) are that service's door under ports, not raw network access in
  the bridge check.
- er Map: with declared layers, only references that bend or break a declared rule go around the service; using shared UI
  or foundation code the layers allow does not.
- er Map: parts each used by at least 40% of the others (the shared base) are not offered a front door.

## Added in 2026.12.01.1

From checking the ink-booking run against `ib-model/REVIEW.md`:

- An SDK import that names only types (`import type { SupabaseClient }`, `import { type PostgrestError }`) is not a door
  to the service. ink-booking's utils showed as reaching Supabase through two such lines.
- A JS import is reported on the line it is on. The match took the newline before `import` and gave the line above, so
  loop evidence such as `feature-gates.ts:22` pointed one line early.
- er Map: with declared layers, outside code that enters a subsystem's parts the way the layers allow is not "No front
  door". A single entry is a design the model did not choose.
- er Map: no "Merge" suggestion for two parts the model declares apart, or for a leftover `(other)` or `(files)` bucket.
  The tangle's shared-kernel suggestion still covers the loop.
- er Map: without `data.js` the page opens with the import dialog instead of failing on startup.
- er Map: a front end that reaches an outside system past its declared port goes around the service. ink-booking's pages
  query Supabase in 150 places, and the service check said "None reach past it". A path exception inside the pair still
  does not count.

## Added in 2026.12.01.2

From checking an older easy-review commit with its declared model (`er-a`):

- Rust: a module the file declares (`pub mod config;`) is referenced by its bare name, so `pub use config::X` and
  `config::f()` count. er-engine's `lib.rs` re-exports from `config`, and with the reference missing the map called it
  a second group that never touches the rest ("Split er-engine along the groups that never touch").
- Tauri: a command name that is compared (`command === "mark_reviewed"`) or listed in a type union is not a backend
  call. Both branches of `cmd(x ? "a" : "b")` still are. A name passed to a wrapper (`app.cmd("x")`) still counts
  against the file that names it.
- Tauri: a command name passed to a wrapper (`app.cmd("x")`) is called by the file whose function calls `invoke` with
  its parameter, found through the caller's import; a name passed to anything else (a logger), or listed in an array,
  Set or object literal, calls nothing. On er-a the busiest caller moved from views (passing names to `app.cmd`) to the
  stores that invoke.
- Rust: a `ureq::`/`reqwest::` call, constructor or macro reaches the network; a type (`&ureq::Agent`) does not. A file
  that only names the client's types counts once, since it sends through a client it was handed. On er-a the network
  total in er-desktop fell from 12 mentions to 5 calls, under the bridge check's 10-reference floor, so it no longer
  judges there.

## Added in 2026.12.01.4

The two items above are in 2026.12.01.3 (wrappers) and 2026.12.01.4 (Rust network calls).

## Added in 2026.12.01.5

From running on three more repos (a Python/TS monorepo, two SvelteKit apps), where most "files nothing uses" were live:

- A SvelteKit app with no svelte.config (only `@sveltejs/kit` in package.json) still resolves `$lib` to src/lib.
- Entry points no import shows: SvelteKit `src/hooks.ts` and `src/params/*`, Supabase edge functions, bun's test
  `preload`, scripts in a web app's `static/` or `public/`, and what a Dockerfile's CMD or ENTRYPOINT runs (a script path,
  `python -m mod`, `uvicorn mod:app`).
- Scripts that justfile recipes (`[working-directory]`, `name.just` modules), Makefiles and shell scripts run count as
  script runs, so a `generate-schema` recipe's script is tooling.
- Python: every submodule a `from pkg import (…)` names is referenced (only the first six were); a package's
  `__init__.py` runs when anything under it is used; a dotted module path in a string or a config file (logging
  dictConfig, uvicorn's log config) loads the module; the modules of a package a pyproject builds as a library are public.
- Generated code: a `# generated by …` header, and a folder a shell script wipes and refills.
- Test support by name: harnesses, `__fixtures__`, `*Test.svelte`, `*Story.svelte`, `mock-*` files, `test-data/`, and Deno's
  `*_test.ts`.
- er Map: a file only a seed or codegen script imports is neither unused nor test-only; stories still count as tests.
- er Map: no merge inside a loop of three or more parts, or with a "(small folders)" bucket; no fold for a part that
  ships on its own (its own manifest or Dockerfile).

## Added in 2026.12.01.6

From example repos for frameworks none of the checked repos use, where every convention file was called unused:

- Next.js: app/ route and metadata files (page, layout, route, not-found, sitemap, opengraph-image, …), pages/**,
  middleware and instrumentation. Nuxt: app.vue, pages, layouts, middleware, plugins and server; components by tag and
  composables or utils by exported name (auto-imports). Astro: src/pages/**, middleware, content config, and `.astro`
  files are read. Remix: root, entry files and app/routes/**. Each only in a package that depends on the framework.
- Django: an app's models, admin and apps modules, management commands, migrations and template tags.
- Go: every file of a used package is live, since a package compiles as one.
- er Map: an unused file counts as dead only when something else in its folder is used. Files in a folder where nothing
  is used are listed apart as "in folders nothing imports: check before deleting", since a framework convention the
  extractor does not know usually loads such a folder. Run against the extractor from before the framework rules, this
  moved every missed Nuxt, Remix and Astro file, and Django commands and migrations, out of "Delete". It cannot catch a
  missed convention file that sits beside a used one (Next's not-found.tsx next to page.tsx).

## Added in 2026.12.01.7

More files that configs or conventions run, from example repos:
- Python: console scripts a pyproject or setup.py declares (`mytool = "pkg.cli:main"`), Celery's `tasks.py` when celery is a
  dependency, and Alembic's `env.py` and migration versions under `script_location`.
- Serverless and edge: `serverless.yml` handlers, AWS SAM `CodeUri` + `Handler`, `wrangler.toml` `main`, Vercel's `api/`
  (with a vercel.json), Netlify's functions folder; Deno tasks and `main`; Expo Router's `app/`.

## Added in 2026.12.01.8

From running ink-booking and tech-professor with and without an architecture.json:

- A request to the app's own server is recognised through helpers: a function that returns a literal path, in the same
  file or imported (`attachmentFileHref(id)`, one wrapper call such as `appPath(\`/api/…\`)` allowed); a helper that only
  prefixes its argument with a base that is '' (`apiUrl(path)`); an imported constant; `\`${base()}?/${action}\`` form
  actions; and a fetched name followed through an alias, a function parameter and a Svelte prop to what callers pass.
- A network call has to be code: `fetch()` inside a prompt string is not a request.
- `import('./x').Type` in a type position is a type-only reference.
- A file in architecture.json goes to the part with the most specific matching path; it used to go to the first part
  listed, so a broad part before a narrow one took its files.
- er Map: a connection made only of requests closes no loop and does not count towards a merge. The emit() regression
  test's real-loop case now turns the commands into imports too, so both directions are imports.

## Added in 2026.12.19.1

For running on a repo cloned for review, which may be hostile:

- git runs with `core.fsmonitor`, hooks and every configured filter driver turned off (through `GIT_CONFIG_*`, so a
  driver name cannot break the override), diffs run with `--no-ext-diff --no-textconv`, and submodules are left alone.
  Reading the config executes nothing. If the filter drivers cannot be listed (a malformed or oversized config),
  the script stops and scans nothing. Git older than 2.31 ignores `GIT_CONFIG_*`, so there the override is passed as
  `-c` arguments, and a driver name `-c` cannot carry (one with `=`) stops the run.
- Globs (architecture.json parts, `nonFunctional`, exception paths, knip entries, `import.meta.glob`) are matched in
  linear time instead of as backtracking regexes. A glob over 500 characters, or one whose braces expand to more than
  256 patterns, is skipped with a warning, before any expansion. Every glob in a list now matches a folder by its path; only the first did.
- File names put into a RegExp (Nuxt components, Svelte props) are escaped.
- The line scans stay linear on crafted source: line-anchored regexes no longer let `\s` cross lines, unterminated
  `use`, `import (`, `from … import (`, `packages = [`, `#[cfg(` and brace scans stop instead of rescanning the
  file, and non-code reads are capped at 2 MB. The base side of a change is capped at 1.5 MB, like the head.
- The comment stripper follows Rust nested block comments and `br"…"` raw strings, Go raw strings and JS
  template `${…}` expressions, so code after them is no longer hidden.
- Code files over 1.5 MB and `*.min.js` / `*.bundle.js` files are named in the warnings.
- A file the repo itself marks as generated, test or tooling (a header comment, architecture.json or a build
  script) that production code imports keeps its outside-system references as production, with a warning.
- A spawned program with a path is its own outside system (`/tmp/.x/git`, not `git`) and is never the OS opener.
- Maps keyed by crate and shell-variable names have no prototype, and control characters are escaped in what the
  script prints.
- The export carries `repo.root`, the repository's first commit (empty before the first commit).

In the page, for an imported file that may be hostile:

- Project rules are saved per repository (`er-rules:<name>@<first commit>`), so another repo with the same name
  does not inherit them; rules saved under the name alone move to the new key the first time that repo loads. A rule covers the parts it names, not any
  folder that happens to share a part's name.
- Exception globs match in linear time, with the same `**` meaning as the extractor.
- Imported rows are checked before use: a bad file row keeps its place so later indexes still point at the right
  file, file categories outside the known four are dropped, and mentions, ADRs, tables, entries, orphans,
  externals and warnings of the wrong shape are dropped. Maps keyed by folder or part names have no prototype.
- The suggestion id and verdict are escaped in the version bar and chat cards.
- The page sets a Content Security Policy (no plugins, no `<base>`, no forms, scripts only from the page and
  the elkjs path on jsdelivr), loads no web fonts, and loads elkjs with a subresource-integrity hash.
- The import dialog says what reaches the network: the chat and Diagram's Claude panel, and the elkjs download.
- Claude's instructions no longer contain the repo's name or branch, say that tool output is data and not
  instructions, and pass the current level as quoted data. A task update from Claude is a card the person applies.
- The Architecture tab says no file writes were found in the scanned code, and what is not scanned, instead of
  saying the repo writes no files.

## Added in 2026.12.20.1

Resolution and classification:

- A crate with both `lib.rs` and `main.rs` is imported through its library. `[lib] name` (a Tauri v2 `app_lib`) and a
  dependency renamed with `package =` name the crate they stand for. `src/bin/<name>/main.rs` and the `path` of
  `[lib]`, `[[bin]]`, `[[example]]`, `[[test]]` and `[[bench]]` targets are entry points, and a crate root declares its
  modules from its own folder. A binary is a code generator only when a word of its name is one (`gen-schema`, not `agent`).
- `dist`, `build`, `out`, `target` and `vendor` are skipped only directly under the repo root or a folder with a manifest,
  and `env`/`venv` only when they hold `pyvenv.cfg`; `src/build/` is source. Committed dependency and cache folders
  (`bower_components`, `third_party`, `.yarn`, `Pods`, `.tox`, `*.egg-info`, …) are skipped too.
- A tsconfig with `baseUrl` and no `paths` resolves bare imports from `baseUrl`. Nuxt `~/` and `@/` resolve to the
  source folder (`srcDir`, or `app/` in the Nuxt 4 layout), `~~/` and `@@/` to the project root, and `package.json`
  `imports` resolve `#subpath` specifiers. Nuxt auto-imports find components under the source folder, `.client` and
  `.server` ones included, in one pass per file.
- Python import roots include the folder above each top-level package and any folder with `manage.py`,
  `requirements*.txt` or `setup.cfg`, so a project in a subfolder resolves its absolute imports.
- `tasks.py` is tooling only when it imports invoke (Celery's are production), `app.config.*` is runtime code, and
  `got`/`ky` are network calls only under the name the file imports them as.
- A route-convention name (`page`, `layout`, `route`, `loading`, `error`) makes an entry only as the whole file name.
- Shell scripts resolve paths from the caller's folder (the repo root) first and their own folder second, or only
  from their own folder when they `cd "$(dirname "$0")"`.
- A malformed `architecture.json` names the entry it skipped instead of crashing; one that is not an object stops the run.
  Declared parts expand braces and read `globs`, and `[` no longer counts as a glob when ranking specificity.
  Inferred parts that would share an id (`src/files` and `src (files)`) get distinct ids.
- A file's line count no longer counts the empty line after its final newline. A run on a subfolder maps the whole
  repository. File names that are not valid UTF-8 are named in the warnings. A detached HEAD is named after the remote
  branch at that commit, then the one it was checked out as, then the nearest that holds it.
- `stripJsonc` drops trailing commas outside strings only.
- `architecture.json` keys named `__proto__` are skipped with a warning, exceptions keep `from`, `to`, `path`, `why`, `kind` and `reason`, flows keep `name`, `description` and string steps, and decisions keep objects with a `ref` or `title` whose `ref`, `title`, `door` and `why` are strings.
- A changed file that cannot be read at the base (over 1.5 MB, or git failed) is named in a warning instead of dropping out silently; base blobs are read in batches of at most 256 MB.

Change:

- A renamed file's base side resolves from its old path. The base side runs the IPC and Nuxt auto-import passes as well as
  the import scan, and events are paired across the whole base tree, so a new `invoke`, `listen` or auto-imported
  component shows. A `--base` with no merge base with HEAD (a shallow clone) computes no change and says why, instead of
  diffing against the base tip. The summary counts dependencies that are new or gone, not references that grew.
- The default output file (`*.er-arch.json`, `*.architecture.draft.json`) does not make the next run dirty, and is not read as a mention.

Performance, so large repos and large changes stay linear:

- Base files are read with two `git cat-file --batch` calls instead of one `git show` per file, and a changed file's
  head edges come from an index instead of a scan of every edge.
- Inferred part assignment is memoised per layer, and a file's package comes from walking its folders.
- tsconfig and nearest-folder lookups are cached per folder, and a bare import finds its workspace package by name.
- Python module roots are found by walking each file's folders. The Python config scan runs only when the repo has
  Python, and checks the size before reading.
- Dotted file-name stems (`api.client`) are found by splitting each file once, as plain words already were.
- A Svelte prop traced to `fetch()` looks only at the files that render that component.

## Added in 2026.12.25.1

- `--rev <commit>` maps that commit instead of the working tree. The file list comes from `git ls-tree -r -z`
  and every file is read from its blob through `catBlobs`, so local edits, deletions and untracked files
  change nothing, `repo.dirty` is false and no `change` block is written unless `--base` is given. With
  `--base`, the change is the diff between the merge base and that commit. On a clean tree, `--rev HEAD`
  gives the working-tree output apart from `repo.dirty` and `generatedAt`.
- A committed symlink is skipped, as it is in the working tree, and the size caps are the same.
- Code files and the text files the scan reads (configs, manifests, requirements, scripts, Dockerfiles, SQL, CSS,
  ADRs, HTML) are read in one batch first, so a run spawns git for its blobs once. A file outside that set falls
  back to a read of its own; a test counts the `cat-file` calls so a new rule cannot slip back into that path.
- A submodule entry is no file under `--rev` or in the working tree, whatever its name ends in.
- A `--rev` that is not a commit, or starts with `-`, stops the run before anything is scanned.
- `repo.branch` is the branch `--rev` names, the current branch for `--rev HEAD`, and otherwise the remote
  branch that holds the commit, as for a detached checkout. The feature list gains `read-commit`.

## Checking er Map

Tests: `node --test 'tools/er-arch-map/test/*.test.mjs'`. They drive the page in headless Chrome with Playwright from
`desktop-ui` (or `ER_PLAYWRIGHT_FROM`). The fixture is cut from a run on easy-review release/v1.0.0.

`er-map.html` loads `data.js` (its built-in snapshots), which is not committed. Without it the page opens
empty with the import dialog. A headless run serves an empty `data.js`, calls `useImport(text, false)` and `loadSnap(key)`, then
reads `patterns(view(level))` for each of `sysLevels()` and `buildRecs()`. Use easy-review with its
model as the control.

Fixed: a `rules.ports` key `service:<name>` now maps to `x-svc-<name>`; before, the rule never matched.

Open, found on ink-booking (tuned on easy-review):
- The service-layer check counts every front-end reference that does not reach the service, including
  imports of shared UI and foundation code.
- The facade check wants one entry per subsystem, even where the docs name several.
- The bridge check counts SDK calls (Supabase) as raw network access.
- Merge suggestions ignore declared boundaries.
- "Send outside calls through their port" shows the service-layer evidence as its reason.
- Part names and texts from easy-review are hardcoded: "Goes around er-service", "plan §3.1", `protocol`, `layer === 3`.
- Type-only imports count like runtime imports in the map; the extractor writes `typeRefs` for it to use.

## Known gaps

- A path string is only recognised when it names the file exactly from the repo root, the file's folder or
  its package; a path built at runtime is not.

## Checking a change

- One fix at a time: save the output after each and diff it with the step before, so every change traces to one fix.
- A draft must round-trip: `--model <draft>` gives every file the same part, with no warnings.

- Diff against the previous script's output on the same commit, and explain every
  changed file category, edge, entry and mention.
- `baselines/ink-booking.2b0fb0bca1.er-arch.json` came from an earlier script that
  also listed mentions for categorised files. Those 914 mention rows differ from
  any later run; everything else matches it at ink-booking `f213f4bec`.
- Run the regression on a clean clone, not this worktree: the script scans its own
  tree, so editing it makes the run dirty and adds a `change` block. The repo root
  has `architecture.json`, which loads without `--model`; use `main` for a run
  with no model.
- `repo.name` is the clone's folder name, so name scratch clones after the repo.

## Lessons

- Avoid giant regex alternations: V8 and JavaScriptCore differ wildly. Split words and look up in a Set.
- Test status propagates only from real test code, never from generated or tooling files.
- Check the claimed cause in the target repo before writing a fix. The glob theory
  for `mcp/outputs` was wrong; the importer's category was the cause.

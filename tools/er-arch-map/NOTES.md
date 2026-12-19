# er-arch-map: deterministic architecture extractor

Status: in-progress

`er-arch-extract.mjs` reads a git repo (plus an optional `architecture.json` model)
and writes `<repo>.er-arch.json` (format `er-arch/1`), which `er-map.html` imports.
No dependencies; Node 18+ or Bun. Same input gives the same output apart from `generatedAt`.

    node er-arch-extract.mjs <repo> -o out.er-arch.json [--model architecture.json] [--base <ref>] [--timings]

`--base main` records what changed since the merge base with main (committed and uncommitted), including which
dependencies the change adds or removes. Without it, uncommitted changes are recorded against HEAD. It writes
`<name>.er-arch.json`; when the repo has no `architecture.json` it also writes
`<name>.architecture.draft.json`: the inferred parts and layers, ready to edit, copy into the repo as
`architecture.json`, and rerun with.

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

## Notes moved out of the code

The code carries no comments (ADR 0076). These reasons and module descriptions used to live beside it.

### er Map modules

- **`builder.js`** — Canvas engine: one editing surface for two contexts. `map` is Map › Diagram at any level: the parts and references as built plus a design layer on top. `blank` is Patterns › Blank canvas: design without code. A design is stored as a diff against the map (by part id and layer name) so it survives a re-import; anything it names that the new import no longer has (a part, a reference, a layer from an older model) is counted as stale instead of silently misapplied. When the model changed, keep the new import's layers in order and slot the designed layers back in where they were; a designed part whose layer came from an older model goes next to what it connects to. Pattern instances bind library roles to real parts and are checked by the pattern's rules; fits are deterministic suggestions with a Lean ledger preview; every instance is a decision record with its door and sources. Claude edits through the same operations as the toolbar. The Lean ledger is inventory added against structural exceptions removed. A change's "Adds N parts" is measured once, from the design the change is applied to, and a fit, the suggestion made from it and the task made from that suggestion all use that same number.
- **`builder.js` fits** — Gateway: an outside system reached from several parts. Separated interface: break an upward reference, or the edge whose inversion opens a loop, by owning the interface below. Facade: several callers reaching into the same lower parts. A reference that follows the declared layers and rules (a service using its adapters) needs no front door. Parts each used by at least 40% of the others are the shared base (utils, types, constants), so a front door in front of them adds nothing. Single writer: a store written from several parts. A reference that follows the declared layers and rules needs no front door, and an edge the model allows on purpose (an exception, a project rule) is not an extra door. A request (kind `m`) crosses a process boundary and imports nothing, so like an event it cannot point up. A build or lint step from a tool part to an outside system is not a door the product uses. Double-clicks are detected on pointer-down: the first click redraws the canvas, so the browser never sees two clicks on one element.
- **`chat.js`** — Claude chat: a drawer on every tab for planning and finding improvements. Claude reads the map through tools (overview, a level in detail, evidence, search, the existing advice, the library), shows what it means on the Map or the Drawing (highlight), proposes changes as previews that you accept into the design or discard, and writes tasks into a list that the Plan tab shows and that copies as `.scratch` issues. A part reference from Claude may be a map id, a name at a level, or a name anywhere. An import id says what identifies an import, so two people comparing numbers can tell whether they read the same one. The Plan tab lists the tasks; the Map shows what Claude pointed at.
- **`drawing.js`** — Drawing: a C4-style container drawing generated from the map, so it cannot drift from the code. Two levels at once: each part is a titled container showing what it holds; layers are titled frames; outside systems get shapes (stores are cylinders). Arrows connect containers, not files, say what flows, and only the strongest references are drawn: exceptions always, then each part's main dependencies. Layout by ELK (Eclipse Layout Kernel), layered top to bottom with right-angle routing. Exports as Mermaid, so the same drawing can live in a README or an ADR and be regenerated. The drawing shows the design layer too (new parts, removed parts, designed arrows, placed patterns), and can show a preview of a proposed change and a highlight, which is how Claude's chat shows its suggestions. With a suggestion showing, anything it changes beyond your design is "proposed"; your own design keeps its marks. It keeps every exception, everything designed, every arrow to an outside system, and each part's two strongest dependencies; outlines show placed patterns and whatever Claude is pointing at. A→B and B→A merge into one two-headed arrow when neither is an exception or designed. Used by the chat to point at parts, optionally on another level, and say why.
- **`pattern-lib.js`** — Pattern library for er Map: the architecture-level patterns, their sources, and the Lean lens. Each entry's diagram is data (`dg`) so the library and the builder draw from one spec: `rows` are layer names, top to bottom; `n: [id, label, row, x (0..1), kind]` where kind is `''` part, `'n'` what the pattern adds, `'o'` outside system, `'s'` store, `'q'` channel/queue; `e: [from, to, kind, label]` where kind is `c` call, `e` event, `m` message/command, `n` network, `d` data/file, `x` what the pattern prevents. Sources: every link was opened and checked on 2026-11-28; books without a free page are cited without a link. A reference is `[source key, what in it, url or '', note]`. The Lean lens is Mary and Tom Poppendieck's seven principles, read as architecture questions. A detector id on the map maps to library entries. Roles and rules are what makes a pattern checkable once it is placed on real parts: `roles: [key, label, many]`; `rules` `t` is `'no'` (no dependency from → to), `'only'` (only `who` may reach `to`), `'has'` (this edge must exist), `'noup'` (no dependency points up among `in`), `'acyclic'` (no loop among `in`). Dependencies are every edge kind except events.
- **`patterns.js`** — Patterns tab: the library (reading pages), the Lean lens, the sources, and the hand-off to the builder. It depends on `pattern-lib.js` and on er Map's globals (`state`, `S`, `byId`, `sysLevels`, `view`, `patterns`, `render`, `esc`, `$`). `libLink` is a small "about this pattern" link for other pages, and `''` when the library has no entry.
- **`rules.js`** — Project rules UI: write down a decision so the map stops reporting it as broken. A rule allows references from one part to another (optionally of one kind), with the reason in words.
- **`versions.js`** — Versions of one import: the code as built, your design, and saved suggestions. A suggestion is a whole design for one level (stored as a diff against the code, like the design), so it survives a reload and a re-import. It is drawn against your design: what it adds or removes is violet and dotted, and your own design stays orange. Accepting replaces your design at that level; discarding keeps it for the record. A suggestion's numbers are measured from the design at that level, since that is what the suggestion is drawn against. The Drawing shows the model for the chosen version, and compares a suggestion with the design when a suggestion is showing at this level.

### er-arch-extract rules

- **Files and tooling** — A `scripts/`, `tools/`, `tooling/` or `ci/` folder is build tooling, except under `src/`, where the name is the code's own word (an MCP server's `tools/`, say) and production code imports it. Code under `docs/` is run by hand or by an agent, not shipped. Test support named by its suffix (`test-data.ts`, `api-test-helpers.ts`, `supabase-mocks.ts`) is checked after the tooling folders, so a mocks generator under `scripts/` stays tooling. Harnesses, fixtures, stories and mock folders are code that exists so tests can run, used by tests on purpose. A folder a shell script wipes and recreates (`out=gen/types; rm -rf "$out"; mkdir -p "$out"`) holds generated files; so does a generated-by header such as `# generated by datamodel-codegen:`.
- **Manifests and scripts** — Files a `package.json` script names are `[file, script name, run by a runner]`, and every one is an entry point. The build-tooling step takes those a runner (node, bun, …) executes from a build, generate, seed or similar step; a file handed to a bundler or linter (`tsup src/index.ts`) is the product, not tooling. Recipes in a justfile (or a `name.just` module) and Makefile run scripts too, including `--working-directory` and `cd … && node …` forms. A crate a justfile or Makefile runs from a build, lint or quality step (`clippy: cargo run -p er-lint-gate`) is tooling unless another crate depends on it at run time; with `--bin`, only that binary. A glob `{a,b}` alternative is expanded before matching (`globRe` treats braces as literal text).
- **Parts** — A SvelteKit route group keeps its parentheses apart from a same-named folder: `src/routes/(auth)` → `src·routes·auth-group`. The most specific matching pattern wins (an exact path over a glob, a longer fixed prefix over a shorter one), so a part listed after a broader one still gets its files; model order breaks ties. Split a part that holds most of the code, one level at a time, and cap the number of parts while keeping the parts with the most functional code, so tests and tooling fold before production folders do. SvelteKit route groups and `src/routes/api` are parts, as is each `src/lib/server` folder of 10 or more code files; other route folders, small server folders and loose files go to `<dir> (other)`. Draft parts list paths that match exactly their files, so the draft works as a model: a `(files)`, `(other)` or `(root files)` part lists its folders (`dir/**`) and loose files by extension (`dir/*.ts`); `(small folders)` lists the paths of each part it folded. Model validation: an exception's `to` may name an outside system the way `rules.ports` does, but a `path` must still match a file.
- **Parsing** — Blanking comments always removes them; string contents are blanked when `blankStrings` is set. Newlines and offsets are kept, so line numbers still point at the source. A fast path skips anything that cannot start a comment or a string. The 0-based line of a position is found from line starts built once per file (slicing per match made big files quadratic). Rust: `crate → module path → file` indexes; a module declared in the file (`pub mod config;`) is in scope by its bare name; a module or item gated on a cfg only tests build (`cfg(test)`, a feature named for tests such as `test-support`, `any(...)` of those, or `all(...)` with one of them) is test code, while `not(test)` and `any(unix, test)` stay production; a module declared inside test code is test code and so is everything it declares in turn; other items gated on a test-only cfg (`use`, `fn`, `impl`) have test lines too; code in a `mod tests` block sits one module deeper. JS/TS: tsconfig paths, Svelte `$lib`, workspace packages; a SvelteKit app is the folder of a `svelte.config` or of a `package.json` depending on `@sveltejs/kit` (the config is optional, and `$lib` still means `src/lib`); `import.meta.glob` and its array form import every matching file, a leading `/` is the Vite root (the folder with `vite.config` or `svelte.config`), and aliases such as `$lib` are not followed there but resolve as imports do elsewhere. Python: module name → file under every plausible root. Go: import path → a representative file in that package. In-repo IPC targets (Tauri / Electron).
- **References** — `typeOnly` is an `import type` or `{ type X }` reference, which the compiler erases, counted per edge (`typeRefs`). A bare import of a known outside SDK is a dependency on that service. Tables and database functions reached through supabase-js (`.from('table')`, `.rpc('fn')`) count only when a `package.json` depends on `@supabase/*`, since `.from('x')` means other things elsewhere; when the repo has SQL, a name counts only if a `CREATE TABLE`, `VIEW` or `FUNCTION` declares it. `import type { SupabaseClient }` or `import { type PostgrestError }` names the SDK's types and calls nothing. `reexports` is `[from, via, defined in, references]` for names used through another crate's re-export; a name another crate re-exports counts against the crate named in the path, while where it is defined is kept apart.
- **Same-origin URLs** — A literal same-origin URL (`fetch("/api/x")`, ``fetch(`/api/files/${id}`)``, `fetch("?/save")`) reaches the app's own server, not an outside system. In a SvelteKit app it resolves to the route's `+server` file or the page's own `+page.server` form actions; a request to its own backend is recorded as an ipc call to that file. A URL built by a helper (`fetch(lectureVoiceSampleHref(v))`, `const href = attachmentFileHref(id)`) is same-origin when the helper, in this file or the module it is imported from, returns a literal path (one wrapper call allowed, such as ``appPath(`/api/x`)``). A helper that only prefixes its argument with a base that is `''` (`apiUrl(path)` returning `` `${getApiBase()}${path}` `` with `getApiBase() { return ''; }`) passes a literal path argument through. A constant counts only when its own value is a literal; only a function definition is searched for its return. A fetched name that is an alias, a parameter of a function in the same file, or a Svelte component prop is followed to the values passed in (`poll(href)` ← `const href = statusHref` ← `<LectureAudioStatus statusHref={lectureAudioStatusHref(id)}>`); `<Comp {statusHref}>` or `statusHref={href}` hands on a value the caller got as its own prop or name. The URL is a literal, a name assigned a literal or a helper's result in the same file, or a helper call. `` `${base()}?/${action}` `` is the page's own form action, whatever path `base()` gives. A line that defines or declares a method named like a network call (`private async fetch(key) {`, an interface's `fetch(keys: Key[]): Promise<R>;`) is not a call: modifiers, or a `:` or `{` right after the parameter list. Detection runs on the original line (string literals intact) but only where the comment-free text still has code; the same text with string contents blanked is built only when a network call might be on the page.
- **Rust network calls** — A call, constructor or macro (`ureq::get(`, `reqwest::Client::new()`) reaches the network; a type (`&ureq::Agent`, `Result<ureq::Response, _>`) only names it, and counts once below if the file has no call. A file that only names the client's types counts once, since it sends through a client it was handed.
- **Imports and lines** — A JS import is reported on the line it is on. The match may start on the character before `import` (the previous line's newline), so the line is taken after it. `code?: import('./fill-blank').FillBlankSpec` names a type: an `import()` in a type position followed by `.Name` is type-only, not `.then(`. `[name, type-only]` means `import type …` makes every name type-only, `{ type X }` only X. A network call has to be code: `A["fetch() retries"]` in a prompt string is not a request; the URL is often on the line after `fetch(`. Python: every submodule a `from pkg import (…)` names is referenced; names from the module itself count only for the first six.
- **Change** — Changed files are re-parsed at the base commit, so this costs one extra parse per changed file. Without `--base`, uncommitted changes are compared with HEAD. The symbols whose count moved are reported with the delta, so a new table read or import shows by name.
- **Rust → web events** — IPC from a web UI to a Tauri backend is a UI string naming a `#[tauri::command]`. A name passed to `invoke()` is called by that file; a name passed to a wrapper (`app.cmd("x")`, a local `controlReviewFlow("x")`) is called by the file whose function calls `invoke()` with its parameter; a name passed to anything else (a logger, a label) calls nothing, nor does a member of an array, `Set` or object literal. A name assigned outside any call (`const command = c ? "a" : "b"`) is called by its own file when that file calls `invoke()` with a variable. A command name compared (`command === "mark_reviewed"`) or listed in a type union (`"a" | "b"`) calls nothing; a file that never mentions `invoke` can still pass a command name to a wrapper. Events pushed from a Rust backend to a web UI (Tauri emit → listen) are matched by event name. ADRs that name an emitted event in a code span let a recorded upward event be told apart from a loop. Rare processes fold into one so test-only commands do not crowd the map.
- **Reachability** — Knip's entry globs are per workspace: what the project itself declares as entry points. Bun's test preload (`bunfig.toml` `preload = ["./src/test-preload.ts"]`), scripts served as-is from a web app's `static/` or `public/` folder (msw's `mockServiceWorker.js`), which nothing imports, and SvelteKit hooks and param matchers and Supabase edge functions are entries. A Dockerfile's `CMD` or `ENTRYPOINT` names a script it runs (`bun /app/svc/src/main.ts`), `python -m pkg.mod`, or `uvicorn pkg.mod:app`. A JS/TS file named by a path string in non-test code is an entry point, as a deploy script naming an edge function is; config files are skipped (a lint config naming a file does not run it), and so are import specifiers, glob patterns and non-JS targets (a Rust file must still be declared by a `mod`). `pathRefs` is `[from, to, line]`.
- **Framework files** — Files a framework loads by where they sit, not by an import, count per package that depends on it: Next.js `app/` and `pages/` routes, middleware and instrumentation; Nuxt pages, layouts, middleware, plugins, server and the root `app.vue`; Astro `src/pages`, middleware and content config; Remix root, entry files and `app/routes`. Nuxt auto-imports: a component by its tag (`<MyButton>`, `<my-button>`), a composable or util by an exported name. Serverless and edge configs name their handlers: `serverless.yml` `handler: src/x.handler`, an AWS SAM template's `CodeUri` + `Handler`, `wrangler.toml` `main`, Vercel's `api/` folder, Netlify's functions folder. Deno tasks run scripts as `package.json` scripts do. Python: console scripts a pyproject or setup.py declares (`mytool = "pkg.cli:main"`), Celery's autodiscovered `tasks.py`, and Alembic's `env.py` and migration versions under its `script_location`. Django loads each installed app's models, admin and apps modules, its management commands, migrations and template tags by where they sit.
- **Python and Go reachability** — Python reachability the import graph does not show: a string naming a module by its dotted path (logging dictConfig's `"pkg.log_filters.Filter"`, a settings entry) loads it; a package a pyproject builds as a library (poetry `packages = [{ include = "x" }]`, hatch wheel `packages = ["src/x"]`) is public, since anything outside the repo may import any of its modules; a package's `__init__.py` runs whenever a module under it is imported or run. The same applies in config files (uvicorn's log config JSON, a YAML dictConfig, setup.cfg). Go compiles every file of a package together: one used file keeps its package's other files alive.
- **Names** — Split each file into words once and look them up in a set. A name counts only as a whole word (`[\w$-]` on neither side). This avoids one pattern with hundreds of alternatives, whose speed depends heavily on the JavaScript engine (V8 and JavaScriptCore each choke on it in different cases).
- **Draft and write** — A part's root folder ships on its own (`unit`: its own manifest or Dockerfile), so folding it into another part is not a code move. Deepest paths first: the first part that matches a file takes it, so `pkgs/a/**` must come before `pkgs/**`.
- **Test fixtures** — `er-map-rules.test.mjs` uses a small hand-made import; its fixture notes describe the hub `svc`, a subsystem group calling a hosted service through its SDK, inferred-layer tangles, a server group entered in three places, a seed script importing `scenarios.ts`, a story keeping a file alive, a lambda that ships on its own (`unit`) and workers calling small parts, and own-route requests. The other test files note the extractor behaviour each fixture covers.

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

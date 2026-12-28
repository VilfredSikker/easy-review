# er Map rules a reader would otherwise "fix"

_Area: tooling._

_Amended by ADR 0212: the app's map also sends each call's direction, whether an exception or a rule allows it, and up to five of its call sites._

The er Map extractor and page scripts in `tools/er-arch-map` carried their reasons as comments (ADR 0076). The ones a competent reader would get wrong without them are recorded here; the release-by-release history stays in `tools/er-arch-map/NOTES.md`. The extractor writes facts and the page labels patterns from them, so most of these rules decide what counts as a fact.

## Extractor: what counts as tooling, test or generated

- A `scripts/`, `tools/`, `tooling/`, `ci/` or `docs/` folder is build tooling only when no `src/` folder sits above it. Under `src/` the name is the code's own word (an MCP server's `tools/`) and production code imports it. Code under `docs/` is run by hand or by an agent, never shipped.
- Test-support names (`*-test-helpers.*`, `*-mocks.*`, harnesses, fixtures, stories, mock folders) are checked after the tooling folders, so a mocks generator under `scripts/` stays tooling.
- A folder a shell script wipes and recreates (`rm -rf "$out"; mkdir -p "$out"`) holds generated files.
- A crate a justfile or Makefile runs from a build, lint or quality step is tooling unless another crate depends on it at run time; with `--bin`, only that binary is.
- Every edge from a categorised file counts as non-functional, so a wrong category on an importer makes everything it imports look test-only.
- A file a `package.json` script names is an entry point, and tooling only when a runner word runs it from a build, generate or seed step; a file handed to a bundler or linter is product code.
- `dist`, `build`, `out`, `target` and `vendor` are build output only directly under the repo root or a folder with a manifest, and `env`/`venv` only when they hold `pyvenv.cfg`. Deeper down the name is the code's own word (`src/build/`), so skipping it everywhere dropped real source. A manifest inside one of these folders does not make it a package root, so a root `build/` with its own `package.json` is still skipped: build tools write manifests into their output.
- `tasks.py` is tooling only when it imports invoke: Celery names its production task modules `tasks.py`. `app.config.*` is runtime configuration (Nuxt, Angular), not a build config.
- A shell script's relative paths resolve from the folder it is run from, taken as the repo root, and then from its own folder, because the caller is unknown; a script that `cd`s to its own folder uses only that.

## Extractor: Rust

- A cfg builds an item only for tests when it is `cfg(test)`, a feature named for tests, an `any(...)` of those, or an `all(...)` with one of them. `not(test)` and `any(unix, test)` are also built outside tests, so they are not test code.
- The cfg text is read from the original source, because the code copy blanks the feature name.
- A module declared inside test code is test code, and so is everything it declares in turn.
- A name another crate re-exports counts against the crate named in the path, and where it is defined is kept apart, so a re-export does not hide the real dependency.
- A call, constructor or macro (`ureq::get(`, `reqwest::Client::new()`) reaches the network; a type only names it and counts once if the file has no call, because a client handed in still sends.
- A module the file declares (`pub mod config;`) is in scope by its bare name, so `use config::X` means `self::config`.
- Line positions come from line starts built once per file; slicing per match made large files quadratic.
- Other crates import a crate's library, never its binary, so when a crate has both `lib.rs` and `main.rs` its root module is `lib.rs`. A crate root (`lib.rs`, `main.rs`, a `bin` target) declares its modules from its own folder, unlike any other file.

## Extractor: JS, Python and Go

- A call is code: `A["fetch() retries"]` in a string is not a request, so detection runs on the original line (strings intact, the URL is often on the next line) but only where the comment-free text still has code. A line that declares a method named like a network call (`private async fetch(key) {`) is not a call.
- An `import()` in a type position followed by `.Name` names a type; only `.then(` loads a module.
- `.from('table')` and `.rpc('fn')` mean a database only when a `package.json` depends on `@supabase/*`, and, when the repo has SQL, only for a name a `CREATE` declares. Importing the SDK's types calls nothing.
- A literal same-origin URL reaches the app's own server, not an outside system, and is recorded as an ipc call to the route's `+server` or the page's form actions. A helper counts as same-origin when it returns a literal path, or passes a literal argument through a base that is `''`. A fetched name that is an alias, a parameter or a Svelte prop is followed to the values passed in.
- A web UI string naming a Tauri command is called by the file that calls `invoke()`, or by the file whose function calls `invoke()` with its parameter when it goes through a wrapper. A name passed to a logger, a label, a comparison, a type union, or held as a member of an array, Set or object literal calls nothing.
- A JS or TS file named by a path string in non-test code is an entry point, as a deploy script naming an edge function is. Config files, import specifiers, glob patterns and non-JS targets are skipped; a Rust file must still be declared by a `mod`.
- A name counts as mentioned only as a whole word (`[\w$-]` on neither side), found by splitting each file into words once and looking them up in a set. One pattern with hundreds of alternatives is fast in one JavaScript engine and slow in another.
- A package a pyproject builds as a library is public: anything outside the repo may import any of its modules. A dotted module path in a string loads it, and a package's `__init__.py` runs whenever a module under it does.
- Go compiles every file of a package together, so one used file keeps the package's other files alive.

## Extractor: change

- A `--base` with no merge base with HEAD computes no change. Falling back to the base tip, as a shallow clone forces, counts the base branch's newer work as this change.
- A dependency is added only when the base had none and removed only when the head has none; a reference that grew or shrank is neither.

## Extractor: parts and draft model

- The most specific matching pattern wins (an exact path over a glob, a longer fixed prefix over a shorter one), so a part listed after a broader one still gets its files; model order breaks ties.
- `er_core::routes` applies the same rule to knowledge and part routes, so the two cannot disagree. `[` and `]` are ordinary characters there too, because SvelteKit and Next.js name folders with them, and a route that names a folder covers the files in it.
- The draft lists the deepest paths first, because the first part that matches a file takes it: `pkgs/a/**` must come before `pkgs/**`.
- A SvelteKit route group keeps its parentheses apart from a same-named folder: `src/routes/(auth)` becomes `src·routes·auth-group`.
- A unit is a part whose root folder ships on its own (its own manifest or Dockerfile), so folding it into another part is not a code move.
- Type-only references (`import type`, `{ type X }`) are counted per edge as `typeRefs`.

## Extractor: reads a commit

- `--rev <commit>` lists the commit's tree and reads every file from its blob, never from the working tree. A map that names a commit then describes that commit: local edits and untracked files cannot leak into it, and a run on a repo cloned for review cannot be steered by anything in its checkout. A caller that caches maps by commit relies on this.
- A committed symlink is skipped, as in the working tree: its blob is a path, and following it would read outside the commit.
- Every blob the scan reads is read in one batch before the scan: the code files and the text files the rules look in. A git process per file costs more than the scan on a repo with hundreds of config, style and doc files, so a rule that starts reading a new kind of file adds it to that batch.
- A `--rev` that starts with `-` is refused before git sees it, so it cannot be read as an option.

## er Map page

- A design is stored as a diff against the map, by part id and layer name, so it survives a re-import. Anything the design names that the new import no longer has is counted as stale rather than silently misapplied. Suggestions in `versions.js` are stored the same way and drawn against the design.
- A request (kind `m`) crosses a process boundary and imports nothing, so like an event it cannot point up. An edge the model allows on purpose (an exception, a project rule) is not an extra door.
- A reference that follows the declared layers and rules needs no front door. Parts each used by at least 40% of the others are the shared base (utils, types, constants), which every part may use directly, so a facade in front of them adds nothing.
- The Drawing keeps every exception, everything designed, every arrow to an outside system and each part's two strongest dependencies; it merges A→B and B→A into one two-headed arrow only when neither is an exception or designed.
- Double-clicks are detected on pointer-down, because the first click redraws the canvas and the browser never sees two clicks on one element.
- A pattern library entry's diagram is data (`dg`) so the library and the builder draw from one spec: `rows` are layer names top to bottom, `n` is `[id, label, row, x (0..1), kind]`. Roles are `[key, label, many]` and rules are `no`, `only`, `has`, `noup` or `acyclic`, which is what makes a pattern checkable once placed on real parts.
- `patterns.js` depends on `pattern-lib.js` and on the globals `er-map.html` defines, so the page loads them in that order.

## Page: patterns and import (2026-12-27)

_Added 2026-12-27, from the rules the page's inline script carried as comments._

- Commands down, events up. When a part sends commands to another and gets events back, and an ADR names those events, the events flow up on purpose and close no loop. A pair with nothing on record is still taken as intentional by its shape: it is listed under its own label and left out of the loop counts.
- A connection made only of requests closes no tangle, for the reason above that a request cannot point up: a page fetching its own API imports no code.
- A path exception inside a pair that otherwise bends is on record, so the pair does not count as going around the service layer.
- Ports are doors to systems the product uses. A bucket of unrelated programs (the folded "other processes", or programs named only at run time) is not one system with doors, and tool parts such as build steps and lint gates are not doors. An SDK call to a named service is that service's door, counted under ports, not as raw network access.
- The merge advice does not merge what the model keeps apart. Parts the model declares apart are split on purpose; a catch-all bucket such as "(other)" or "(files)" is not a component; inside a tangle of three or more parts, merging two leaves the loop; and requests between two parts tie no code together, so they do not count toward merging.
- Unused code is listed apart when a framework may load it. A dead file beside live ones is reported as unused. A folder where nothing is used is more often loaded by a convention the extractor does not know (routes, plugins, migrations, commands), so its files are listed to check, not to delete.
- A count of files is the real one. The import keeps a few sample files per pair of parts, but counts every file.
- An old saved import key holds its name unescaped, so an `@` or a `%XX` in it reads more than one way. The page takes every name the key could hold, the decoded one and each split at an `@`, rather than guessing one.
- An `architecture.json` dropped on the page is recognised and refused as an import. It is the extractor's input, often with `//` comments, and people drop it by mistake.

## Page tests

- `data.js` holds the built-in snapshots and is not committed, so the page tests serve an empty one.
- Tests that run the extractor build a small git repo in a temp folder; a worktree has no `node_modules`, so Playwright is also looked up in the main checkout.

## Findings computed by the app

The app does not embed the er Map page (it breaks the desktop's content security policy), so `er_core::arch` reads an er-arch/1 file and computes the findings it shows: layering, central parts, port bypasses and unreferenced folders. It reads the whole system level only, where a group counts as one part, and production references only, as the page does by default.

- The page is the reference. A test compares the findings with labels the page produced for the same file, and the fixtures pin the extractor version they were made with. `crates/er-core/src/arch/fixtures/make.mjs` remakes both after a change to the extractor or the page.
- A port bypass is reported for git, the disk and outside services only. The page also marks a skipped port for the network and other programs.
- Rules a person saved in the page live in that browser, so the app cannot apply them. Only the exceptions in `architecture.json` count.
- Exception path globs are matched as the page matches them, not as `er_core::routes` matches a route: a route that names a folder covers its files, and an exception path does not.

# Desktop unit tests compile rune modules themselves and share module mocks

_Area: tooling._

The desktop's unit tests run under `bun test`, which loads TypeScript but does not compile Svelte runes. A store written as a `.svelte.ts` module cannot be imported by a test as it is, and Bun runs every test file in one process.

## Decision

- **Logic worth testing lives in plain TypeScript beside the store that uses it.** A test of that logic imports it directly and needs no compiler.
- **A test that needs the store itself compiles it.** It registers a Bun plugin that runs the module through the Svelte compiler on load, and imports the store only after the plugin is in place. A test that uses Svelte's reactive classes also points `svelte/reactivity` at its client build.
- **A module mock is shared by the whole run.** `mock.module` replaces the module for every test file in the process, not only the one that called it. So a mock must be safe for every other test, or pass through to the real module everything it does not fake.

## Consequences

- A test can see another file's mock, and which one wins can depend on the order the files ran in. A test that fails alone but passes in the suite, or the reverse, is the first thing to check against this.
- Each rune test carries its own plugin setup rather than a shared preload, so the compile step is visible in the file that needs it.

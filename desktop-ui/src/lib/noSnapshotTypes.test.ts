import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

// CONTEXT.md lists "snapshot" under Avoid for a resource. The page's types
// are views of resources, so no declared type may end in `Snapshot`.
// Variables and functions such as `tourSnapshot` are not declarations of a
// type and pass. No generated binding is exempt: er-engine's
// `ArenaRunSnapshot` has none, and a binding named that way would fail here.
const SRC = join(import.meta.dir, "..");
// A declaration starts a line or follows `;`, a brace or a tag's `>`, which
// is where a one-line `<script>` puts it.
const DECLARATION =
  /(?:^|[;{}>])[ \t]*(?:export[ \t]+)?(?:default[ \t]+)?(?:declare[ \t]+)?(?:abstract[ \t]+)?(?:interface|type|class|(?:const[ \t]+)?enum)[ \t]+(\w*Snapshot)\b/gm;
// A re-export can name a type too: `export { X as FooSnapshot }`.
const REEXPORT = /\bexport[ \t]+(?:type[ \t]+)?\{([^}]*)\}/g;
const ALIAS = /\bas[ \t]+(\w*Snapshot)\b/g;

function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "node_modules" ? [] : sources(path);
    return /\.(ts|svelte)$/.test(entry.name) ? [path] : [];
  });
}

export function snapshotTypeNames(text: string): string[] {
  const declared = [...text.matchAll(DECLARATION)].map((m) => m[1]);
  const aliased = [...text.matchAll(REEXPORT)].flatMap((m) => [...m[1].matchAll(ALIAS)].map((a) => a[1]));
  return [...declared, ...aliased];
}

describe("type names", () => {
  test("none ends in Snapshot", () => {
    const found = sources(SRC).flatMap((file) =>
      file === import.meta.path
        ? []
        : snapshotTypeNames(readFileSync(file, "utf8")).map((name) => `${file.slice(SRC.length + 1)}: ${name}`),
    );
    expect(found).toEqual([]);
  });

  test("the scan sees type, interface and class declarations but not variables", () => {
    expect(snapshotTypeNames("export interface FooSnapshot {}\ntype BarSnapshot = X;\nclass BazSnapshot {}")).toEqual([
      "FooSnapshot",
      "BarSnapshot",
      "BazSnapshot",
    ]);
    expect(snapshotTypeNames("const tourSnapshot = 1;\nfunction fromSnapshot() {}")).toEqual([]);
  });

  test("the scan sees const enums, default interfaces, one-line scripts and re-exports", () => {
    expect(snapshotTypeNames("const enum FooSnapshot { A }")).toEqual(["FooSnapshot"]);
    expect(snapshotTypeNames("export declare const enum FooSnapshot { A }")).toEqual(["FooSnapshot"]);
    expect(snapshotTypeNames("export default interface FooSnapshot {}")).toEqual(["FooSnapshot"]);
    expect(snapshotTypeNames('<script lang="ts">type FooSnapshot = 1;</script>')).toEqual(["FooSnapshot"]);
    expect(snapshotTypeNames("export type { X as FooSnapshot } from './x';")).toEqual(["FooSnapshot"]);
    expect(snapshotTypeNames("export { type X, Y as FooSnapshot };")).toEqual(["FooSnapshot"]);
    expect(snapshotTypeNames("import { X as fromSnapshot } from './x';")).toEqual([]);
  });
});

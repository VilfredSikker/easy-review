import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

// CONTEXT.md lists "snapshot" under Avoid for a resource. The page's types
// are views of resources, so no declared type may end in `Snapshot`.
// Variables and functions such as `tourSnapshot` are not declarations of a
// type and pass. No generated binding is exempt: er-engine's
// `ArenaRunSnapshot` has none, and a binding named that way would fail here.
const SRC = join(import.meta.dir, "..");
const DECLARATION = /^[ \t]*(?:export[ \t]+)?(?:declare[ \t]+)?(?:abstract[ \t]+)?(?:interface|type|class|enum)[ \t]+(\w*Snapshot)\b/gm;

function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "node_modules" ? [] : sources(path);
    return /\.(ts|svelte)$/.test(entry.name) ? [path] : [];
  });
}

export function snapshotTypeNames(text: string): string[] {
  return [...text.matchAll(DECLARATION)].map((m) => m[1]);
}

describe("type names", () => {
  test("none ends in Snapshot", () => {
    const found = sources(SRC).flatMap((file) =>
      file.endsWith("noSnapshotTypes.test.ts")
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
});

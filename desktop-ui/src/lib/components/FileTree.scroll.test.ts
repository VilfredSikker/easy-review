import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const fileTree = readFileSync(join(here, "FileTree.svelte"), "utf8");

describe("FileTree viewport tracking", () => {
  it("re-reads scrollTop in the ResizeObserver callback so a restored scroll is not stale", () => {
    const callback = fileTree.match(/new ResizeObserver\(\(\) => \{([\s\S]*?)\n\s*\}\);/)?.[1] ?? "";
    expect(callback).toContain("viewportHeight = el.clientHeight;");
    expect(callback).toContain("scrollTop = el.scrollTop;");
  });
});

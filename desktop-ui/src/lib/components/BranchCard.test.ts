import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const card = readFileSync(join(here, "BranchCard.svelte"), "utf8");

describe("BranchCard label chips", () => {
  it("truncates a long label and keeps the full text in a title", () => {
    const chip = card.match(/<span title=\{label\} class="([^"]*)">\{label\}<\/span>/);
    expect(chip).not.toBeNull();
    expect(chip?.[1]).toContain("max-w-full");
    expect(chip?.[1]).toContain("truncate");
  });
});

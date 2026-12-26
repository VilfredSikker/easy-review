import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "OverviewMemory.svelte"), "utf8");

describe("OverviewMemory", () => {
  it("learns whether the service took an edit", () => {
    expect(src).toContain('await app.cmd("edit_memory", { remote, edit }, { throwOnError: true });');
  });

  it("keeps typed text until the service takes it", () => {
    expect(src).toContain('if (await send({ kind: "add", text })) adding = "";');
    expect(src).toContain('if ((await send({ kind: "edit", id, text })) && editing === id) editing = null;');
    expect(src).not.toContain('adding = "";\n    await send');
  });

  it("puts a refused toggle back", () => {
    expect(src).toContain("onchange={(e) => void toggle(e.currentTarget, entry.id, entry.enabled)}");
    expect(src).toContain("box.checked = enabled;");
  });
});

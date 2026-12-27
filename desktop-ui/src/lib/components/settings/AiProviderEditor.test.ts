import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "AiProviderEditor.svelte"), "utf8");

describe("AiProviderEditor delete", () => {
  it("removes a provider or a model only on the confirming click", () => {
    for (const name of ["removeProvider", "removeModel"]) {
      const body = src.slice(src.indexOf(`async function ${name}`));
      expect(body.slice(0, body.indexOf("settingsResource.delete"))).toContain("if (!confirmedDelete(");
    }
  });
});

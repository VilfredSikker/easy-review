import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "FileHeaderContent.svelte"), "utf8");

describe("FileHeaderContent mark reviewed", () => {
  const body = src.slice(src.indexOf("async function toggleReviewed"), src.indexOf("const pathParts"));

  it("waits on the write and undoes the optimistic collapse when it fails", () => {
    expect(body).toContain('await app.cmd("mark_reviewed", { path }, { throwOnError: true });');
    expect(body).toContain("diffFileCollapse.expand(path);\n      return;");
  });

  it("scrolls past the file only once the write lands", () => {
    expect(body.indexOf("await afterCollapse(path)")).toBeGreaterThan(body.indexOf("diffFileCollapse.expand(path)"));
  });

  it("leaves the error toast to app.cmd", () => {
    expect(body).not.toContain("showToast");
  });
});

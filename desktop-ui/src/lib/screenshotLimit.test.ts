import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { MAX_SCREENSHOT_BYTES, dataUrlBytes, screenshotTooLarge } from "./screenshotLimit";

/** A data URL whose payload decodes to exactly `bytes` bytes. */
function dataUrlOf(bytes: number): string {
  const whole = Math.floor(bytes / 3) * 4;
  const tail = bytes % 3 === 0 ? "" : bytes % 3 === 1 ? "AA==" : "AAA=";
  return `data:image/png;base64,${"A".repeat(whole)}${tail}`;
}

describe("screenshotTooLarge", () => {
  test("counts the decoded bytes, padding included", () => {
    expect(dataUrlBytes("data:image/png;base64,iVBORw0KGgo=")).toBe(8);
    for (const n of [0, 1, 2, 3, 10]) expect(dataUrlBytes(dataUrlOf(n))).toBe(n);
  });

  test("passes a screenshot at the limit and none", () => {
    expect(screenshotTooLarge(null)).toBeNull();
    expect(screenshotTooLarge(dataUrlOf(MAX_SCREENSHOT_BYTES))).toBeNull();
  });

  test("refuses a screenshot one byte over the limit, with a message", () => {
    expect(screenshotTooLarge(dataUrlOf(MAX_SCREENSHOT_BYTES + 1))).toContain("too large");
  });

  test("the composer checks the size before it saves, and keeps itself open", () => {
    const source = readFileSync(join(import.meta.dir, "components", "AnnotationComposer.svelte"), "utf8");
    const save = source.slice(source.indexOf("function saveComposer"), source.indexOf("async function captureScreenshot"));
    expect(save.indexOf("screenshotTooLarge(")).toBeGreaterThan(-1);
    expect(save.indexOf("screenshotTooLarge(")).toBeLessThan(save.indexOf("onSave("));
  });
});

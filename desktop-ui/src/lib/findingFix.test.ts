import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FindingFix } from "$lib/protocol/generated/FindingFix";
import { fixLines, reseededPromoteBody, sentPromoteBody } from "./findingFix";

const here = dirname(fileURLToPath(import.meta.url));
const card = readFileSync(join(here, "components", "InlineFinding.svelte"), "utf8");
const overview = readFileSync(join(here, "components", "overview", "OverviewFindings.svelte"), "utf8");

function fix(applies: boolean, improved = "let a = b.get(i);\n"): FindingFix {
  return { existing_code: "let a = b[i];\r\nlet c = a;", improved_code: improved, applies };
}

describe("finding fix", () => {
  it("tells the reviewer when the fix landed", () => {
    const applied = card.slice(card.indexOf("async function applyFix"));
    const sent = applied.indexOf('app.cmd("apply_finding_fix"');
    const notice = applied.indexOf('app.showToast("success", FIX_APPLIED_NOTICE)');
    expect(sent).toBeGreaterThan(0);
    expect(notice).toBeGreaterThan(sent);
    expect(notice).toBeLessThan(applied.indexOf("catch"));
  });

  it("splits the removed and added lines, dropping a trailing newline and CR", () => {
    expect(fixLines(fix(true))).toEqual({
      removed: ["let a = b[i];", "let c = a;"],
      added: ["let a = b.get(i);"],
    });
    expect(fixLines(fix(true, "")).added).toEqual([]);
  });

  it("is drawn only when the wire carries it, and its button only when it applies", () => {
    expect(card).toContain("{#if finding.fix}");
    expect(card).toContain("{#if finding.fix.applies}");
    const block = card.slice(card.indexOf("{#if finding.fix}"));
    expect(block.indexOf("{#if finding.fix.applies}")).toBeGreaterThan(0);
    expect(card).toContain("diff-del");
    expect(card).toContain("diff-add");
  });

  it("applies only from the confirm step, never on the first click", () => {
    const first = card.indexOf(">Apply fix</button>");
    expect(first).toBeGreaterThan(0);
    expect(card).toContain("onclick={() => (confirmingFix = true)}");
    const send = card.indexOf('app.cmd("apply_finding_fix"');
    expect(send).toBeGreaterThan(0);
    const confirm = card.indexOf("onclick={applyFix}");
    expect(confirm).toBeGreaterThan(card.indexOf("{#if confirmingFix}"));
    expect(card.match(/app\.cmd\("apply_finding_fix"/g)).toHaveLength(1);
  });

  it("previews the service-built body and sends it unedited as null", () => {
    expect(sentPromoteBody("same", "same")).toBeNull();
    expect(sentPromoteBody("edited", "same")).toBe("edited");
    for (const src of [card, overview]) {
      expect(src).toContain("sentPromoteBody(body,");
      expect(src).toContain("promote_body");
      expect(src).not.toMatch(/function (build)?[pP]romoteBody/);
    }
  });

  it("sends no body for an unedited thread promote, so the service builds its own escaped one", () => {
    const thread = readFileSync(join(here, "components", "InlineThread.svelte"), "utf8");
    expect(thread).toContain("sentPromoteBody(body, buildPromoteBody())");
  });

  it("follows the built body until the reader edits it, and reseeds for another source", () => {
    const seeded = { sourceId: "q-1", body: "old" };
    const rebuilt = { sourceId: "q-1", body: "new" };
    expect(reseededPromoteBody("old", seeded, rebuilt)).toBe("new");
    expect(reseededPromoteBody("typed", seeded, rebuilt)).toBe("typed");
    expect(reseededPromoteBody("typed", seeded, { sourceId: "q-2", body: "other" })).toBe("other");
    const modal = readFileSync(join(here, "components", "PromoteModal.svelte"), "utf8");
    expect(modal).toContain("body = reseededPromoteBody(body, seed, incoming);");
  });
});

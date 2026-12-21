import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const src = readFileSync(join(here, "DispositionMenu.svelte"), "utf8");
const finding = readFileSync(join(here, "InlineFinding.svelte"), "utf8");

describe("DispositionMenu", () => {
  it("opens an anchored menu with one item per answer", () => {
    expect(src).toContain("<AnchoredMenu {pos} onClose={close}>");
    expect(src).toContain("{#each DISPOSITION_CHOICES as choice (choice.kind)}");
    expect(src).toContain("onclick={() => answer(choice.kind)}");
  });

  it("takes an optional reason capped at the er-core limit", () => {
    expect(src).toContain("maxlength={MAX_DISPOSITION_REASON_CHARS}");
    expect(src).toContain('placeholder="Why? (optional)"');
  });

  it("offers to remember why once a reason is typed", () => {
    expect(src).toContain('<input type="checkbox" bind:checked={remember} disabled={reason.trim() === ""} />');
    expect(src).toContain("onanswer(disposition, given, kept);");
  });

  it("offers Fixed only while the finding is open", () => {
    expect(src).toContain('disabled={choice.kind === "fixed" && resolved}');
  });

  it("is the finding card's one dismiss, sent with the answer", () => {
    expect(finding).toContain("<DispositionMenu resolved={finding.resolved} onanswer={dismiss} />");
    expect(finding).toContain(
      "app.cmd(dismissCommand(disposition, reason, remember), dismissArgs(finding.id, disposition, reason))",
    );
    expect(finding).not.toContain(">Dismiss finding</button>");
  });
});

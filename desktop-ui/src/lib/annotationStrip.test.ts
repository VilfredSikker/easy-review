import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import {
  AnnotationStrip,
  MAX_NOTE_BYTES,
  SELECTION_ANCHOR,
  STRIP_HINT,
  noteBytes,
  selectionTarget,
  targetLabel,
  targetLost,
  type StripDeps,
} from "./annotationStrip";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { BrowserDraftView } from "$lib/protocol/generated/BrowserDraftView";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { Command } from "$lib/protocol/generated/Command";
import type { PaintedView } from "$lib/protocol/generated/PaintedView";

const VIEW: PaintedView = { repo_root: "/work/northwind/ledger", pr_number: null, branch: "main", mode: "branch" };
const TAB = 3;
const locator = { selector: "#email", frame_chain: [], shadow_chain: [], fingerprint: "input||Email" };
const rect = { left: 10, top: 20, width: 200, height: 24 };

function select(document = 5): BrowserRuntimeMessage {
  return {
    tab: TAB,
    generation: 2,
    document,
    message: {
      source: "page",
      body: {
        kind: "select",
        v: 1,
        doc: `2.${document}`,
        payload: { target: { locator, description: 'input "Email"', rect, dom_context: null } },
      },
    },
  };
}

function region(): BrowserRuntimeMessage {
  return {
    tab: TAB,
    generation: 2,
    document: 5,
    message: { source: "page", body: { kind: "region_select", v: 1, doc: "2.5", payload: { rect, limitation: "cross_origin_frame" } } },
  };
}

function anchorUpdate(state: "resolved" | "missing" | "ambiguous", document = 5, id = SELECTION_ANCHOR): BrowserRuntimeMessage {
  return {
    tab: TAB,
    generation: 2,
    document,
    message: { source: "page", body: { kind: "anchor_update", v: 1, doc: `2.${document}`, payload: { updates: [{ id, state, rect: null }] } } },
  };
}

function draft(id = "draft-1"): BrowserDraftView {
  const target = selectionTarget(select(), { width: 1000, height: 700 });
  if (!target) throw new Error("no target");
  return { draft: id, generation: 2, document: 5, view: VIEW, page: "http://localhost:5173/form.html", target, client_id: "ui-abc-1" };
}

const ACK: Ack = { changed: [{ key: { kind: "view", tab: TAB }, version: 9 }], created: "draft-1" };

function harness(reply: (command: Command) => Promise<Ack> = async () => ACK) {
  const sent: Command[] = [];
  const cleared: number[] = [];
  const exited: number[] = [];
  const waited: number[] = [];
  let focused = 0;
  const deps: StripDeps = {
    send: async (command) => {
      sent.push(command);
      return reply(command);
    },
    whenAt: async (_key, version) => {
      waited.push(version);
    },
    painted: () => VIEW,
    page: () => "http://localhost:5173/form.html",
    focusShell: async () => {
      focused += 1;
    },
    clearSelection: (tab) => cleared.push(tab),
    exitAnnotate: (tab) => exited.push(tab),
  };
  return { strip: new AnnotationStrip(deps), sent, cleared, exited, waited, focused: () => focused };
}

describe("the selection a draft opens on", () => {
  it("takes a select's locator and a region's limitation, with the pane's viewport", () => {
    const picked = selectionTarget(select(), { width: 999.6, height: 700.2 });
    expect(picked).toEqual({ locator, description: 'input "Email"', rect, dom_context: null, limitation: null, viewport: { width: 1000, height: 700 } });
    const area = selectionTarget(region(), { width: 800, height: 600 });
    expect(area?.locator).toBeNull();
    expect(area?.limitation).toBe("cross_origin_frame");
    expect(area && targetLabel(area)).toBe("Region inside another site's frame");
    expect(selectionTarget(anchorUpdate("missing"), { width: 1, height: 1 })).toBeNull();
  });

  it("measures the note in bytes, as the backend does", () => {
    expect(noteBytes("é")).toBe(2);
    expect(MAX_NOTE_BYTES).toBe(8192);
  });
});

describe("AnnotationStrip", () => {
  it("opens a draft on a selection, waits for the view, then gives the strip the keyboard", async () => {
    const { strip, sent, waited, focused } = harness();
    const target = selectionTarget(select(), { width: 1000, height: 700 });
    if (!target) throw new Error("no target");
    expect(await strip.select(TAB, select(), target, null)).toBe("opened");
    expect(sent).toEqual([
      { kind: "open_browser_draft", tab: TAB, view: VIEW, generation: 2, document: 5, page: "http://localhost:5173/form.html", target, replace: false },
    ]);
    expect(waited).toEqual([9]);
    expect(focused()).toBe(1);
    expect(strip.state(TAB).focus).toBe(1);
    expect(strip.state(TAB).targetState).toBe("resolved");
  });

  it("still opens the next selection after the host refused one", async () => {
    let calls = 0;
    const { strip } = harness(async () => {
      calls += 1;
      if (calls === 1) throw new Error("The page changed before the note opened");
      return ACK;
    });
    const target = selectionTarget(select(), { width: 1000, height: 700 });
    if (!target) throw new Error("no target");
    expect(await strip.select(TAB, select(), target, null)).toBe("refused");
    expect(strip.state(TAB).opening).toBe(false);
    expect(await strip.select(TAB, select(), target, null)).toBe("opened");
  });

  it("asks before a new selection replaces the open draft, and never swaps on its own", async () => {
    const { strip, sent, cleared } = harness();
    const target = selectionTarget(region(), { width: 800, height: 600 });
    if (!target) throw new Error("no target");
    expect(await strip.select(TAB, region(), target, draft())).toBe("asked");
    expect(sent).toEqual([]);
    expect(strip.state(TAB).replacing?.target).toEqual(target);
    strip.keep(TAB);
    expect(strip.state(TAB).replacing).toBeNull();
    expect(cleared).toEqual([TAB]);
    expect(sent).toEqual([]);

    await strip.select(TAB, region(), target, draft());
    expect(await strip.replace(TAB)).toBe("opened");
    expect(sent.map((c) => c.kind === "open_browser_draft" && c.replace)).toEqual([true]);
  });

  it("steps back on Escape: the replace prompt, then the strip, then annotate mode, keeping the draft", async () => {
    const { strip, sent, exited } = harness();
    const target = selectionTarget(select(), { width: 1000, height: 700 });
    if (!target) throw new Error("no target");
    strip.setText(TAB, "Label is cut off");
    await strip.select(TAB, select(), target, draft());
    expect(strip.escape(TAB, draft())).toBe("keep_target");
    expect(strip.escape(TAB, draft())).toBe("collapse");
    expect(strip.state(TAB).collapsed).toBe(true);
    expect(strip.escape(TAB, draft())).toBe("exit");
    expect(exited).toEqual([TAB]);
    expect(strip.text(TAB)).toBe("Label is cut off");
    expect(sent).toEqual([]);
    strip.expand(TAB);
    expect(strip.state(TAB).collapsed).toBe(false);
  });

  it("discards the draft and its text, and clears the page's selection", async () => {
    const { strip, sent, cleared } = harness(async () => ({ changed: [], created: null }));
    strip.setText(TAB, "Label is cut off");
    await strip.discard(TAB, draft());
    expect(sent).toEqual([{ kind: "discard_browser_draft", tab: TAB, draft: "draft-1" }]);
    expect(strip.text(TAB)).toBe("");
    expect(cleared).toEqual([TAB]);
  });

  it("sends the text only on save, and keeps draft and text when the save fails", async () => {
    let fail = true;
    const { strip, sent, cleared } = harness(async (command) => {
      if (command.kind === "save_browser_draft" && fail) {
        throw new Error("This note was started in another view; return to that view to save it");
      }
      return { changed: [{ key: { kind: "ui_annotations", tab: TAB }, version: 4 }], created: "ui-abc-1" };
    });
    strip.setText(TAB, "Label");
    strip.setText(TAB, "Label is cut off");
    expect(sent).toEqual([]);
    expect(await strip.save(TAB, draft())).toBe(false);
    expect(strip.text(TAB)).toBe("Label is cut off");
    expect(strip.state(TAB).error).toContain("return to that view");
    expect(cleared).toEqual([]);
    fail = false;
    expect(await strip.save(TAB, draft())).toBe(true);
    expect(sent).toEqual([
      { kind: "save_browser_draft", tab: TAB, view: VIEW, draft: "draft-1", text: "Label is cut off" },
      { kind: "save_browser_draft", tab: TAB, view: VIEW, draft: "draft-1", text: "Label is cut off" },
    ]);
    expect(strip.text(TAB)).toBe("");
    expect(strip.state(TAB).error).toBeNull();
    expect(cleared).toEqual([TAB]);
  });

  it("refuses a note over 8 KiB or an empty one before sending", async () => {
    const { strip, sent } = harness();
    strip.setText(TAB, "   ");
    expect(await strip.save(TAB, draft())).toBe(false);
    strip.setText(TAB, "é".repeat(MAX_NOTE_BYTES / 2 + 1));
    expect(await strip.save(TAB, draft())).toBe(false);
    expect(strip.state(TAB).error).toBe("The note is over 8 KiB");
    expect(sent).toEqual([]);
  });

  it("keeps each tab's text apart, outside any component", () => {
    const { strip } = harness();
    strip.setText(TAB, "Label is cut off");
    strip.setText(4, "Wrong total");
    expect(strip.text(TAB)).toBe("Label is cut off");
    expect(strip.text(4)).toBe("Wrong total");
  });

  it("says the target is gone when the page reports the draft's selection missing or ambiguous", () => {
    const { strip } = harness();
    strip.anchors(TAB, anchorUpdate("missing"), draft());
    expect(targetLost(strip.state(TAB).targetState)).toBe(true);
    strip.anchors(TAB, anchorUpdate("resolved"), draft());
    expect(targetLost(strip.state(TAB).targetState)).toBe(false);
    strip.anchors(TAB, anchorUpdate("ambiguous", 6), draft());
    strip.anchors(TAB, anchorUpdate("missing", 5, "ui-other"), draft());
    expect(targetLost(strip.state(TAB).targetState)).toBe(false);
    strip.anchors(TAB, anchorUpdate("ambiguous"), draft());
    expect(targetLost(strip.state(TAB).targetState)).toBe(true);
  });
});

describe("AnnotationStrip.svelte", () => {
  const src = readFileSync(join(import.meta.dir, "components", "AnnotationStrip.svelte"), "utf8");

  it("shows the hint line and the page's note count", () => {
    expect(src).toContain("{STRIP_HINT}");
    expect(STRIP_HINT).toBe("Click to select, drag for a region, hold Space to use the page");
    expect(src).toContain("count");
  });

  it("draws the draft with its new marker, target, field and three buttons", () => {
    for (const id of ["strip-new", "strip-target", "strip-note", "strip-save", "strip-discard", "strip-cancel"]) {
      expect(src).toContain(`data-testid="${id}"`);
    }
    expect(src).toContain("Target no longer on page");
  });

  it("asks Replace target? and offers Retry after a failed save", () => {
    expect(src).toContain("Replace target?");
    expect(src).toContain("Retry");
  });

  it("binds the note to the tab's text store, not to component state", () => {
    expect(src).toContain("annotationStrip.text(tab)");
    expect(src).toContain("annotationStrip.setText(tab");
    expect(src).not.toContain("browserSendToPage");
    expect(src).not.toMatch(/invoke\(/);
  });

  it("handles Escape itself so the page and the shell's own Escape never see it twice", () => {
    expect(src).toContain('e.key === "Escape"');
    expect(src).toContain("e.stopPropagation()");
    expect(src).toContain("annotationStrip.escape(tab, draft)");
  });
});

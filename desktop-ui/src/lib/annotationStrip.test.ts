import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import {
  AnnotationStrip,
  MAX_NOTE_BYTES,
  SELECTION_ANCHOR,
  STRIP_HINT,
  UNSUPPORTED_TEXT,
  canRecapture,
  canRemoveImage,
  imageView,
  noteBytes,
  selectionTarget,
  shouldTakeFocus,
  storedByClient,
  targetLabel,
  targetLost,
  waitsForImage,
  type StripDeps,
} from "./annotationStrip";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { BrowserAnnotationRow } from "$lib/protocol/generated/BrowserAnnotationRow";
import type { BrowserDraftView } from "$lib/protocol/generated/BrowserDraftView";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { Command } from "$lib/protocol/generated/Command";
import type { PaintedView } from "$lib/protocol/generated/PaintedView";
import type { Resource } from "$lib/protocol/generated/Resource";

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
  return {
    draft: id,
    generation: 2,
    document: 5,
    view: VIEW,
    page: "http://localhost:5173/form.html",
    target,
    client_id: "ui-abc-1",
    image: { status: "none" },
  };
}

const ACK: Ack = { changed: [{ key: { kind: "view", tab: TAB }, version: 9 }], created: "draft-1" };

function harness(
  reply: (command: Command) => Promise<Ack> = async () => ACK,
  extra: Partial<StripDeps> = {},
) {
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
    stored: () => false,
    mayTakeFocus: () => true,
    focusShell: async () => {
      focused += 1;
    },
    clearSelection: (tab) => cleared.push(tab),
    exitAnnotate: (tab) => exited.push(tab),
    ...extra,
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
    await Promise.resolve();
    expect(sent).toEqual([
      { kind: "open_browser_draft", tab: TAB, view: VIEW, generation: 2, document: 5, target, replace: false },
      { kind: "capture_browser_draft", tab: TAB, draft: "draft-1" },
    ]);
    expect(waited[0]).toBe(9);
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
    expect(sent.filter((c) => c.kind === "open_browser_draft").map((c) => c.kind === "open_browser_draft" && c.replace)).toEqual([true]);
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
      return { changed: [{ key: { kind: "browser_annotations", tab: TAB }, version: 4 }], created: "ba-00000000000000a1" };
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

  it("does not take the keyboard from another shell field when a selection arrives", async () => {
    const { strip, focused } = harness(undefined, { mayTakeFocus: () => false });
    const target = selectionTarget(select(), { width: 1000, height: 700 });
    if (!target) throw new Error("no target");
    expect(await strip.select(TAB, select(), target, null)).toBe("opened");
    expect(focused()).toBe(0);
    expect(strip.state(TAB).focus).toBe(0);
  });

  it("treats a save whose reply was lost as saved once its row is stored", async () => {
    const { strip, cleared } = harness(
      async () => {
        throw new Error("This note is no longer open");
      },
      { stored: (_tab, id) => id === "ui-abc-1" },
    );
    strip.setText(TAB, "Label is cut off");
    expect(await strip.save(TAB, draft())).toBe(true);
    expect(strip.state(TAB).error).toBeNull();
    expect(strip.text(TAB)).toBe("");
    expect(cleared).toEqual([TAB]);
  });

  it("finds a lost save's row by the draft's client id in browser_annotations(tab)", () => {
    const rows = [{ id: "ba-00000000000000a1", clientId: "ui-abc-1" }] as unknown as BrowserAnnotationRow[];
    expect(storedByClient({ kind: "browser_annotations", rows, error: null }, "ui-abc-1")).toBe(true);
    expect(storedByClient({ kind: "browser_annotations", rows, error: null }, "ba-00000000000000a1")).toBe(false);
    expect(storedByClient({ kind: "ui_annotations", rows: [{ id: "ui-abc-1" }] } as unknown as Resource, "ui-abc-1")).toBe(false);
    expect(storedByClient(undefined, "ui-abc-1")).toBe(false);
  });

  it("gives up on a save that never answers and offers Retry with the text kept", async () => {
    const { strip } = harness(() => new Promise<Ack>(() => {}), { saveTimeoutMs: 20 });
    strip.setText(TAB, "Label is cut off");
    expect(await strip.save(TAB, draft())).toBe(false);
    expect(strip.state(TAB).saving).toBe(false);
    expect(strip.state(TAB).error).toContain("Retry");
    expect(strip.text(TAB)).toBe("Label is cut off");
  });

  it("ignores Discard and Replace while a save is in flight", async () => {
    let finish: (ack: Ack) => void = () => {};
    const { strip, sent } = harness((command) =>
      command.kind === "save_browser_draft" ? new Promise<Ack>((resolve) => (finish = resolve)) : Promise.resolve(ACK),
    );
    const target = selectionTarget(region(), { width: 800, height: 600 });
    if (!target) throw new Error("no target");
    await strip.select(TAB, region(), target, draft());
    strip.setText(TAB, "Label is cut off");
    const saving = strip.save(TAB, draft());
    await strip.discard(TAB, draft());
    expect(await strip.replace(TAB)).toBe("refused");
    expect(strip.text(TAB)).toBe("Label is cut off");
    finish({ changed: [], created: "ui-abc-1" });
    expect(await saving).toBe(true);
    expect(sent.map((command) => command.kind)).toEqual(["save_browser_draft"]);
  });

  it("forgets the text and state of a closed tab", () => {
    const { strip } = harness();
    strip.setText(TAB, "Label is cut off");
    strip.setText(4, "Wrong total");
    strip.expand(4);
    strip.retain([TAB]);
    expect(strip.text(TAB)).toBe("Label is cut off");
    expect(strip.text(4)).toBe("");
    expect(strip.state(4).focus).toBe(0);
  });

  it("takes focus unless the reviewer is typing in another shell field", () => {
    const field = (tagName: string, testid?: string) =>
      ({ tagName, isContentEditable: false, dataset: testid ? { testid } : {} }) as unknown as Element;
    expect(shouldTakeFocus(false, field("INPUT"))).toBe(true);
    expect(shouldTakeFocus(true, field("BODY"))).toBe(true);
    expect(shouldTakeFocus(true, field("INPUT"))).toBe(false);
    expect(shouldTakeFocus(true, field("TEXTAREA", "strip-note"))).toBe(true);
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

describe("the draft's screenshot", () => {
  const captured = { status: "captured", asset_id: "ba-asset-0123456789abcdef", width: 348, height: 246 } as const;

  it("shows a preview with Remove image and Recapture, and only Recapture without one", () => {
    const preview = imageView(captured);
    expect(preview).toEqual({ kind: "preview", assetId: "ba-asset-0123456789abcdef", width: 348, height: 246 });
    expect([canRemoveImage(preview), canRecapture(preview)]).toEqual([true, true]);
    const failed = imageView({ status: "unavailable", reason: "The page changed during the capture" });
    expect([canRemoveImage(failed), canRecapture(failed)]).toEqual([false, true]);
    const none = imageView({ status: "none" });
    expect([canRemoveImage(none), canRecapture(none)]).toEqual([false, true]);
    const busy = imageView({ status: "capturing" });
    expect([canRemoveImage(busy), canRecapture(busy)]).toEqual([false, false]);
    const unsupported = imageView({ status: "unsupported" });
    expect(unsupported).toEqual({ kind: "unsupported", reason: UNSUPPORTED_TEXT });
    expect(UNSUPPORTED_TEXT).toBe("Screenshot unavailable on this platform");
    expect([canRemoveImage(unsupported), canRecapture(unsupported)]).toEqual([false, false]);
  });

  it("captures after the strip lays out, and Recapture and Remove image send their commands", async () => {
    let laidOut = 0;
    const { strip, sent } = harness(async () => ACK, {
      afterLayout: async () => {
        laidOut += 1;
      },
    });
    const withImage = { ...draft(), image: captured };
    expect(await strip.recapture(TAB, withImage)).toBe(true);
    expect(laidOut).toBe(1);
    expect(await strip.removeImage(TAB, withImage)).toBe(true);
    expect(sent).toEqual([
      { kind: "capture_browser_draft", tab: TAB, draft: "draft-1" },
      { kind: "remove_browser_draft_image", tab: TAB, draft: "draft-1" },
    ]);
    expect(await strip.removeImage(TAB, draft())).toBe(false);
    expect(await strip.recapture(TAB, { ...draft(), image: { status: "capturing" } })).toBe(false);
    expect(sent.length).toBe(2);
  });

  it("keeps the image while the text changes, and a save without an image still sends", async () => {
    const { strip, sent } = harness(async () => ({ changed: [], created: null }));
    const withImage = { ...draft(), image: captured };
    strip.setText(TAB, "Total is clipped");
    strip.setText(TAB, "Total is clipped at 125 %");
    expect(sent).toEqual([]);
    expect(imageView(withImage.image).kind).toBe("preview");
    const failed = { ...draft(), image: { status: "unavailable", reason: "The page did not answer in time" } } as const;
    expect(await strip.save(TAB, failed)).toBe(true);
    expect(sent.map((command) => command.kind)).toEqual(["save_browser_draft"]);
  });

  it("waits for a running capture before Save, and offers no Recapture while a new target is pending", async () => {
    const { strip, sent } = harness(async () => ({ changed: [], created: null }));
    strip.setText(TAB, "Total is clipped");
    const busy = { ...draft(), image: { status: "capturing" } } as const;
    expect(waitsForImage(imageView(busy.image))).toBe(true);
    expect(await strip.save(TAB, busy)).toBe(false);
    expect(sent).toEqual([]);
    const target = selectionTarget(region(), { width: 800, height: 600 });
    if (!target) throw new Error("no target");
    const withImage = { ...draft(), image: captured };
    expect(await strip.select(TAB, region(), target, withImage)).toBe("asked");
    expect(await strip.recapture(TAB, withImage)).toBe(false);
    expect(sent).toEqual([]);
    strip.keep(TAB);
    expect(await strip.recapture(TAB, withImage)).toBe(true);
    expect(sent.map((command) => command.kind)).toEqual(["capture_browser_draft"]);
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

  it("leaves Escape in the note field to the shell's one Escape handler", () => {
    const keydown = src.slice(src.indexOf("function onNoteKeydown"), src.indexOf("function save()"));
    expect(keydown).not.toContain("Escape");
  });

  it("shows the screenshot from the host, never through the page", () => {
    for (const id of ["strip-image", "strip-preview", "strip-remove-image", "strip-recapture", "strip-image-unsupported"]) {
      expect(src).toContain(`data-testid="${id}"`);
    }
    expect(src).toContain("readDraftImage(tab");
    expect(src).toContain("canRecapture(image) && strip.replacing === null");
    expect(src).toContain("waitsForImage(image)");
  });

  it("disables Discard and Replace while a save is in flight", () => {
    for (const id of ["strip-replace", "strip-discard"]) {
      const at = src.indexOf(`data-testid="${id}"`);
      expect(src.slice(src.lastIndexOf("<button", at), at)).toContain("disabled={strip.saving}");
    }
  });
});

import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  handlePinDeletePayload,
  PinDeleteConfirm,
  pinDeleteTarget,
  type PinDeleteOptions,
  type PinDeleteTarget,
} from "./pinDelete";

const rows = [
  { id: "ui-aaa", text: "Header wraps on narrow screens." },
  { id: "ui-bbb", text: "Button label is cut off." },
  { id: "ui-ccc", text: "Footer link goes nowhere." },
];

function setup(options: PinDeleteOptions = {}) {
  let clock = 1_000;
  const seen: (PinDeleteTarget | null)[] = [];
  const deleted: string[] = [];
  const confirm = new PinDeleteConfirm(
    (t) => seen.push(t),
    (id) => deleted.push(id),
    { windowMs: 60_000, armDelayMs: 500, cooldownMs: 3_000, now: () => clock, ...options },
  );
  return {
    confirm,
    seen,
    deleted,
    advance(ms: number) {
      clock += ms;
    },
  };
}

describe("pinDeleteTarget", () => {
  it("names the pin by its number on the page", () => {
    expect(pinDeleteTarget(rows, "ui-bbb")).toEqual({ id: "ui-bbb", index: 2, text: "Button label is cut off." });
  });

  it("refuses an id the page does not show", () => {
    expect(pinDeleteTarget(rows, "ui-zzz")).toBeNull();
    expect(pinDeleteTarget(rows, "")).toBeNull();
    expect(pinDeleteTarget(rows, 7)).toBeNull();
    expect(pinDeleteTarget(rows, undefined)).toBeNull();
  });
});

describe("a page's delete request", () => {
  it("a forged request for an off-page id shows no bar", () => {
    const t = setup();
    expect(handlePinDeletePayload({ __er_pin_delete: true, id: "ui-forged" }, t.confirm, rows)).toBe(true);
    expect(t.confirm.target).toBeNull();
    expect(t.seen).toEqual([]);
  });

  it("an on-page id shows the bar and deletes nothing", () => {
    const t = setup();
    handlePinDeletePayload({ __er_pin_delete: true, id: "ui-ccc" }, t.confirm, rows);
    expect(t.confirm.target).toEqual({ id: "ui-ccc", index: 3, text: "Footer link goes nowhere." });
    t.advance(60_000);
    expect(t.deleted).toEqual([]);
  });

  it("other payloads are not this handler's", () => {
    const t = setup();
    expect(handlePinDeletePayload({ __er_location: true }, t.confirm, rows)).toBe(false);
    expect(handlePinDeletePayload({ __er_pin_delete: "true", id: "ui-aaa" }, t.confirm, rows)).toBe(false);
    expect(t.confirm.target).toBeNull();
  });
});

describe("PinDeleteConfirm", () => {
  it("a click inside the arm delay does nothing", () => {
    const t = setup();
    t.confirm.request(rows, "ui-aaa");
    t.advance(499);
    expect(t.confirm.ready).toBe(false);
    expect(t.confirm.confirm(rows)).toBe(false);
    expect(t.deleted).toEqual([]);
    expect(t.confirm.target?.id).toBe("ui-aaa");
  });

  it("a click after the arm delay deletes once", () => {
    const t = setup();
    t.confirm.request(rows, "ui-aaa");
    t.advance(500);
    expect(t.confirm.confirm(rows)).toBe(true);
    expect(t.deleted).toEqual(["ui-aaa"]);
    expect(t.confirm.target).toBeNull();
    expect(t.confirm.confirm(rows)).toBe(false);
    expect(t.deleted).toEqual(["ui-aaa"]);
  });

  it("a confirm for a pin already gone sends nothing", () => {
    const t = setup();
    t.confirm.request(rows, "ui-aaa");
    t.advance(600);
    expect(t.confirm.confirm(rows.slice(1))).toBe(false);
    expect(t.deleted).toEqual([]);
  });

  it("a repeat request while the bar is up neither swaps the target nor restarts the delay", () => {
    const t = setup();
    t.confirm.request(rows, "ui-aaa");
    t.advance(400);
    expect(t.confirm.request(rows, "ui-aaa")).toBe(false);
    expect(t.confirm.request(rows, "ui-bbb")).toBe(false);
    t.advance(100);
    expect(t.confirm.target?.id).toBe("ui-aaa");
    expect(t.confirm.ready).toBe(true);
  });

  it("after a cancel, requests are refused for a while, and longer each time", () => {
    const t = setup();
    t.confirm.request(rows, "ui-aaa");
    t.confirm.cancel();
    expect(t.confirm.target).toBeNull();
    expect(t.seen.at(-1)).toBeNull();
    t.advance(2_999);
    expect(t.confirm.request(rows, "ui-aaa")).toBe(false);
    t.advance(1);
    expect(t.confirm.request(rows, "ui-aaa")).toBe(true);
    t.confirm.cancel();
    t.advance(5_999);
    expect(t.confirm.request(rows, "ui-aaa")).toBe(false);
    t.advance(1);
    expect(t.confirm.request(rows, "ui-aaa")).toBe(true);
  });

  it("a delete clears the backoff", () => {
    const t = setup();
    t.confirm.request(rows, "ui-aaa");
    t.confirm.cancel();
    t.advance(3_000);
    t.confirm.request(rows, "ui-aaa");
    t.advance(500);
    t.confirm.confirm(rows);
    expect(t.confirm.request(rows, "ui-bbb")).toBe(true);
  });

  it("retain cancels the bar when its pin leaves the page", () => {
    const t = setup();
    t.confirm.request(rows, "ui-bbb");
    t.confirm.retain(rows);
    expect(t.confirm.target?.id).toBe("ui-bbb");
    t.confirm.retain(rows.filter((r) => r.id !== "ui-bbb"));
    expect(t.confirm.target).toBeNull();
  });

  it("lapses on its own after the window, and the lapse counts as a cancel", async () => {
    const t = setup({ windowMs: 20 });
    t.confirm.request(rows, "ui-aaa");
    await new Promise((r) => setTimeout(r, 250));
    expect(t.confirm.target).toBeNull();
    expect(t.seen.at(-1)).toBeNull();
    expect(t.confirm.request(rows, "ui-aaa")).toBe(false);
  });
});

describe("BrowserView's pin delete", () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const view = readFileSync(join(here, "components", "BrowserView.svelte"), "utf8");
  const bar = readFileSync(join(here, "components", "PinDeleteConfirmBar.svelte"), "utf8");

  it("a page request leaves focus where it was", () => {
    expect(view).not.toMatch(/pinDelete\w*\??\.focus\(/);
    expect(bar).not.toContain(".focus(");
    expect(bar).not.toContain("autofocus");
  });

  it("sends delete_ui_annotation only from the confirm's delete callback", () => {
    expect(view.match(/"delete_ui_annotation"/g)?.length).toBe(1);
    const start = view.indexOf("new PinDeleteConfirm(");
    const at = view.indexOf('"delete_ui_annotation"');
    expect(start).toBeGreaterThan(-1);
    expect(at).toBeGreaterThan(start);
    expect(at).toBeLessThan(view.indexOf("\n  );", start));
  });
});

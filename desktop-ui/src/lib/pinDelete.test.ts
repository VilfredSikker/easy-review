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
  const refused: [string, number][] = [];
  const confirm = new PinDeleteConfirm(
    (t) => seen.push(t),
    (id) => deleted.push(id),
    { windowMs: 60_000, armDelayMs: 500, cooldownMs: 3_000, now: () => clock, ...options },
  );
  return {
    confirm,
    seen,
    deleted,
    refused,
    advance(ms: number) {
      clock += ms;
    },
    page(id: unknown) {
      return handlePinDeletePayload({ __er_pin_delete: true, id }, confirm, rows, (pin, ms) => refused.push([pin, ms]));
    },
    touch() {
      confirm.pointer(40, 12);
    },
    move() {
      confirm.pointer(40, 12);
      confirm.pointer(41, 12);
    },
    armed(id: string) {
      confirm.request(rows, id, "page");
      confirm.pointer(40, 12);
      confirm.pointer(41, 12);
      clock += 500;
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
    expect(t.page("ui-forged")).toBe(true);
    expect(t.confirm.target).toBeNull();
    expect(t.seen).toEqual([]);
  });

  it("an on-page id shows the bar and deletes nothing", () => {
    const t = setup();
    t.page("ui-ccc");
    expect(t.confirm.target).toEqual({ id: "ui-ccc", index: 3, text: "Footer link goes nowhere." });
    t.advance(30_000);
    expect(t.confirm.confirm(rows)).toBe(false);
    expect(t.deleted).toEqual([]);
  });

  it("other payloads are not this handler's", () => {
    const t = setup();
    expect(handlePinDeletePayload({ __er_location: true }, t.confirm, rows)).toBe(false);
    expect(handlePinDeletePayload({ __er_pin_delete: "true", id: "ui-aaa" }, t.confirm, rows)).toBe(false);
    expect(t.confirm.target).toBeNull();
  });
});

describe("Delete becomes ready only after the pointer moves in the bar", () => {
  it("time alone never readies Delete", () => {
    const t = setup();
    t.page("ui-aaa");
    t.advance(9_000);
    expect(t.confirm.ready).toBe(false);
    expect(t.confirm.readyAt).toBeNull();
    expect(t.confirm.confirm(rows)).toBe(false);
    expect(t.deleted).toEqual([]);
  });

  it("a click within the delay after the first move does nothing", () => {
    const t = setup();
    t.page("ui-aaa");
    t.advance(2_000);
    t.move();
    t.advance(499);
    expect(t.confirm.ready).toBe(false);
    expect(t.confirm.confirm(rows)).toBe(false);
    expect(t.deleted).toEqual([]);
    expect(t.confirm.target?.id).toBe("ui-aaa");
  });

  it("later moves do not push the delay back", () => {
    const t = setup();
    t.page("ui-aaa");
    t.move();
    t.advance(300);
    t.move();
    t.advance(200);
    expect(t.confirm.ready).toBe(true);
  });

  it("a click after the delay deletes once", () => {
    const t = setup();
    t.armed("ui-aaa");
    expect(t.confirm.confirm(rows)).toBe(true);
    expect(t.deleted).toEqual(["ui-aaa"]);
    expect(t.confirm.target).toBeNull();
    expect(t.confirm.confirm(rows)).toBe(false);
    expect(t.deleted).toEqual(["ui-aaa"]);
  });

  it("events at one resting position never ready Delete", () => {
    const t = setup();
    t.page("ui-aaa");
    for (let i = 0; i < 5; i++) {
      t.confirm.pointer(300, 14);
      t.advance(1_000);
    }
    expect(t.confirm.readyAt).toBeNull();
    expect(t.confirm.ready).toBe(false);
  });

  it("the first position only records where the pointer was", () => {
    const t = setup();
    t.page("ui-aaa");
    t.confirm.pointer(300, 14);
    t.advance(2_000);
    t.confirm.pointer(300, 15);
    expect(t.confirm.readyAt).not.toBeNull();
    t.advance(499);
    expect(t.confirm.ready).toBe(false);
    t.advance(1);
    expect(t.confirm.ready).toBe(true);
  });

  it("a position seen before the bar does not count for it", () => {
    const t = setup();
    t.confirm.pointer(300, 14);
    t.page("ui-aaa");
    t.confirm.pointer(301, 14);
    expect(t.confirm.readyAt).toBeNull();
  });

  it("a move before any bar does not ready the next one", () => {
    const t = setup();
    t.move();
    t.page("ui-aaa");
    t.advance(1_000);
    expect(t.confirm.ready).toBe(false);
  });

  it("a confirm for a pin already gone sends nothing", () => {
    const t = setup();
    t.armed("ui-aaa");
    expect(t.confirm.confirm(rows.slice(1))).toBe(false);
    expect(t.deleted).toEqual([]);
  });
});

describe("repeat requests and backoff", () => {
  it("a repeat page request while the bar is up changes nothing", () => {
    const t = setup();
    t.page("ui-aaa");
    t.move();
    t.advance(400);
    t.page("ui-aaa");
    t.page("ui-bbb");
    t.advance(100);
    expect(t.confirm.target?.id).toBe("ui-aaa");
    expect(t.confirm.ready).toBe(true);
  });

  it("a lapse of a page-raised bar backs off, longer each time", () => {
    const t = setup({ windowMs: 60_000 });
    t.page("ui-aaa");
    t.touch();
    t.confirm.cancel("page");
    t.advance(2_999);
    t.page("ui-aaa");
    expect(t.confirm.target).toBeNull();
    expect(t.refused).toEqual([["ui-aaa", 1]]);
    t.advance(1);
    t.page("ui-aaa");
    expect(t.confirm.target?.id).toBe("ui-aaa");
    t.touch();
    t.confirm.cancel("page");
    t.advance(5_999);
    t.page("ui-aaa");
    expect(t.confirm.target).toBeNull();
    t.advance(1);
    t.page("ui-aaa");
    expect(t.confirm.target?.id).toBe("ui-aaa");
  });

  it("the user's Keep on a page-raised bar backs off, so the page cannot raise it again at once", () => {
    const t = setup();
    t.page("ui-aaa");
    t.touch();
    t.confirm.cancel("user");
    t.page("ui-aaa");
    expect(t.confirm.target).toBeNull();
    expect(t.refused).toEqual([["ui-aaa", 3_000]]);
    t.advance(3_000);
    t.page("ui-aaa");
    expect(t.confirm.target?.id).toBe("ui-aaa");
  });

  it("the pin going away is not a strike", () => {
    const t = setup();
    t.page("ui-bbb");
    expect(t.confirm.target?.id).toBe("ui-bbb");
    t.confirm.retain(rows.filter((r) => r.id !== "ui-bbb"));
    expect(t.confirm.target).toBeNull();
    t.page("ui-ccc");
    expect(t.confirm.target?.id).toBe("ui-ccc");
    expect(t.refused).toEqual([]);
  });

  it("a bar that ends without any pointer event is not a strike", async () => {
    const t = setup({ windowMs: 20 });
    t.page("ui-aaa");
    t.confirm.cancel("user");
    t.page("ui-aaa");
    expect(t.confirm.target?.id).toBe("ui-aaa");
    await new Promise((r) => setTimeout(r, 250));
    expect(t.confirm.target).toBeNull();
    t.page("ui-aaa");
    expect(t.confirm.target?.id).toBe("ui-aaa");
    expect(t.refused).toEqual([]);
  });

  it("a bar that received a pointer event is still a strike", () => {
    const t = setup();
    t.page("ui-aaa");
    t.touch();
    t.confirm.cancel("user");
    t.page("ui-aaa");
    expect(t.confirm.target).toBeNull();
    expect(t.refused).toEqual([["ui-aaa", 3_000]]);
  });

  it("a host request skips the backoff and can replace a host bar", () => {
    const t = setup();
    t.page("ui-aaa");
    t.touch();
    t.confirm.cancel("page");
    expect(t.confirm.request(rows, "ui-bbb", "host")).toEqual({ ok: true });
    expect(t.confirm.request(rows, "ui-ccc", "host")).toEqual({ ok: true });
    expect(t.confirm.target?.id).toBe("ui-ccc");
    t.confirm.cancel("user");
    t.advance(3_000);
    t.page("ui-aaa");
    expect(t.confirm.target?.id).toBe("ui-aaa");
  });

  it("a page request cannot replace a host bar", () => {
    const t = setup();
    t.confirm.request(rows, "ui-bbb", "host");
    t.page("ui-aaa");
    expect(t.confirm.target?.id).toBe("ui-bbb");
  });

  it("a delete clears the backoff", () => {
    const t = setup();
    t.page("ui-aaa");
    t.touch();
    t.confirm.cancel("page");
    t.advance(3_000);
    t.armed("ui-aaa");
    t.confirm.confirm(rows);
    t.page("ui-bbb");
    expect(t.confirm.target?.id).toBe("ui-bbb");
  });

  it("lapses on its own after the window, and a lapse is a strike", async () => {
    const t = setup({ windowMs: 20 });
    t.page("ui-aaa");
    t.touch();
    await new Promise((r) => setTimeout(r, 250));
    expect(t.confirm.target).toBeNull();
    expect(t.seen.at(-1)).toBeNull();
    t.page("ui-aaa");
    expect(t.confirm.target).toBeNull();
    expect(t.refused.length).toBe(1);
  });
});

describe("BrowserView's pin delete", () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const view = readFileSync(join(here, "components", "BrowserView.svelte"), "utf8");
  const bar = readFileSync(join(here, "components", "PinDeleteConfirmBar.svelte"), "utf8");

  it("the bar never takes focus and hands out no element to focus", () => {
    expect(bar).not.toContain(".focus(");
    expect(bar).not.toContain("autofocus");
    expect(bar).not.toContain("$bindable");
  });

  it("names delete_ui_annotation once, for the confirm's delete callback", () => {
    expect(view.split('"delete_ui_annotation"').length).toBe(2);
  });
});

import { describe, expect, it } from "bun:test";
import { PinDeleteConfirm, pinDeleteTarget, type PinDeleteTarget } from "./pinDelete";

const rows = [
  { id: "ui-aaa", text: "Header wraps on narrow screens." },
  { id: "ui-bbb", text: "Button label is cut off." },
  { id: "ui-ccc", text: "Footer link goes nowhere." },
];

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

describe("PinDeleteConfirm", () => {
  it("a request only arms the confirm; it deletes nothing", () => {
    const seen: (PinDeleteTarget | null)[] = [];
    const confirm = new PinDeleteConfirm((t) => seen.push(t), 60_000);
    expect(confirm.request(rows, "ui-ccc")).toBe(true);
    expect(confirm.target?.index).toBe(3);
    expect(seen).toEqual([{ id: "ui-ccc", index: 3, text: "Footer link goes nowhere." }]);
    confirm.cancel();
  });

  it("ignores a request for a pin that is not on the page", () => {
    const seen: (PinDeleteTarget | null)[] = [];
    const confirm = new PinDeleteConfirm((t) => seen.push(t), 60_000);
    expect(confirm.request(rows, "ui-forged")).toBe(false);
    expect(confirm.target).toBeNull();
    expect(seen).toEqual([]);
  });

  it("confirm hands back the id once and clears", () => {
    const confirm = new PinDeleteConfirm(() => {}, 60_000);
    confirm.request(rows, "ui-aaa");
    expect(confirm.confirm(rows)).toBe("ui-aaa");
    expect(confirm.target).toBeNull();
    expect(confirm.confirm(rows)).toBeNull();
  });

  it("confirm hands back nothing when the pin is already gone", () => {
    const confirm = new PinDeleteConfirm(() => {}, 60_000);
    confirm.request(rows, "ui-aaa");
    expect(confirm.confirm(rows.slice(1))).toBeNull();
  });

  it("a later request replaces the earlier one", () => {
    const confirm = new PinDeleteConfirm(() => {}, 60_000);
    confirm.request(rows, "ui-aaa");
    confirm.request(rows, "ui-bbb");
    expect(confirm.confirm(rows)).toBe("ui-bbb");
  });

  it("cancel clears the pending pin", () => {
    const seen: (PinDeleteTarget | null)[] = [];
    const confirm = new PinDeleteConfirm((t) => seen.push(t), 60_000);
    confirm.request(rows, "ui-aaa");
    confirm.cancel();
    expect(confirm.target).toBeNull();
    expect(seen.at(-1)).toBeNull();
    expect(confirm.confirm(rows)).toBeNull();
  });

  it("lapses on its own after the window", async () => {
    const seen: (PinDeleteTarget | null)[] = [];
    const confirm = new PinDeleteConfirm((t) => seen.push(t), 10);
    confirm.request(rows, "ui-aaa");
    await new Promise((r) => setTimeout(r, 30));
    expect(confirm.target).toBeNull();
    expect(seen.at(-1)).toBeNull();
    expect(confirm.confirm(rows)).toBeNull();
  });
});

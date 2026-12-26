import { describe, expect, it } from "bun:test";
import { ScrollMemory, scrollMemoryKey } from "./scrollMemory";
import { scrollSnapshot } from "./scrollSnapshot";

function pane(top = 0) {
  const target = new EventTarget();
  const el = Object.assign(target, { scrollTop: top });
  const scrollTo = (next: number) => {
    el.scrollTop = next;
    el.dispatchEvent(new Event("scroll"));
  };
  return { el: el as unknown as HTMLElement, scrollTo };
}

const KEY = scrollMemoryKey("/northwind|branch|ledger", "overview");

describe("ScrollMemory", () => {
  it("brings a page back to where the reader left it", () => {
    const memory = new ScrollMemory();
    const first = pane();
    const stop = memory.keep(first.el, KEY, true);
    first.scrollTo(420);
    stop();
    const again = pane();
    memory.keep(again.el, KEY, true);
    expect(again.el.scrollTop).toBe(420);
  });

  it("keeps each tab's page apart", () => {
    const memory = new ScrollMemory();
    const ledger = pane();
    memory.keep(ledger.el, KEY, true);
    ledger.scrollTo(300);
    const invoices = pane();
    memory.keep(invoices.el, scrollMemoryKey("/northwind|branch|invoices", "overview"), true);
    expect(invoices.el.scrollTop).toBe(0);
    expect(memory.recall(KEY)).toBe(300);
  });

  it("stops listening when the page goes", () => {
    const memory = new ScrollMemory();
    const shown = pane();
    const stop = memory.keep(shown.el, KEY, true);
    shown.scrollTo(120);
    stop();
    shown.scrollTo(900);
    expect(memory.recall(KEY)).toBe(120);
  });

  it("leaves the scroll alone when told not to restore, and still records it", () => {
    const memory = new ScrollMemory();
    const first = pane();
    memory.keep(first.el, KEY, true);
    first.scrollTo(200);
    const jumped = pane(50);
    memory.keep(jumped.el, KEY, false);
    expect(jumped.el.scrollTop).toBe(50);
    jumped.scrollTo(75);
    expect(memory.recall(KEY)).toBe(75);
  });

  it("does nothing without a tab to key on", () => {
    const memory = new ScrollMemory();
    const shown = pane(10);
    memory.keep(shown.el, null, true);
    shown.scrollTo(40);
    expect(shown.el.scrollTop).toBe(40);
    expect(memory.recall(KEY)).toBeUndefined();
  });
});

describe("scrollSnapshot", () => {
  it("captures and restores the element's scroll", () => {
    const shown = pane(180);
    let el: HTMLElement | null = shown.el;
    const snapshot = scrollSnapshot(() => el);
    expect(snapshot.capture()).toBe(180);
    snapshot.restore(64);
    expect(shown.el.scrollTop).toBe(64);
    el = null;
    expect(snapshot.capture()).toBe(0);
    expect(() => snapshot.restore(10)).not.toThrow();
  });
});

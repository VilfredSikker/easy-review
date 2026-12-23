import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";

const source = await Bun.file(new URL("../../crates/er-desktop/src/frame_script.rs", import.meta.url).pathname).text();
const script = /FRAME_SCRIPT: &str = r#"([\s\S]*?)"#;/.exec(source)?.[1];
if (!script) throw new Error("FRAME_SCRIPT not found in frame_script.rs");

const CARD = '[data-er-overlay="pin-card"]';
const pin = (id: string, text: string, top: number) => ({
  id,
  index: id === "ann-1" ? 1 : 2,
  text,
  label: "div",
  box: [100, top, 200, 50],
  viewport: [1000, 800],
});

let browser: Browser;
let page: Page;

beforeAll(async () => {
  browser = await chromium.launch({ headless: true });
}, 20_000);

afterAll(async () => {
  await browser?.close();
});

beforeEach(async () => {
  await page?.close();
  page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
  await page.setContent("<body style=\"margin:0\"></body>");
  await page.evaluate(() => {
    const sent: unknown[] = [];
    Reflect.set(window, "sent", sent);
    Reflect.set(window, "__TAURI_INTERNALS__", {
      invoke: (_cmd: string, args: { payload: unknown }) => {
        sent.push(args.payload);
        return Promise.resolve();
      },
    });
  });
  await page.addScriptTag({ content: script });
  await sync([pin("ann-1", "first", 100)]);
  await page.click('[data-er-pin="ann-1"]');
  await page.waitForSelector(CARD);
});

async function sync(items: ReturnType<typeof pin>[]) {
  await page.evaluate((list) => {
    const receive = Reflect.get(window, "__er_receiveHostMessage") as (d: unknown) => void;
    receive({ __er_sync_pins: true, items: list });
  }, items);
}

async function pressAt(selector: string, dx?: number, dy?: number, button: "left" | "right" = "left") {
  const box = await page.locator(selector).boundingBox();
  if (!box) throw new Error(`${selector} has no box`);
  await page.mouse.move(box.x + (dx ?? box.width / 2), box.y + (dy ?? box.height / 2));
  await page.mouse.down({ button });
}

async function reported(): Promise<unknown[]> {
  return page.evaluate(() => Reflect.get(window, "sent") as unknown[]);
}

describe("frame script ready report", () => {
  it("names its document, the same one each time", async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("load")));
    const names = (await reported())
      .filter((payload) => (payload as { __er_ready?: boolean }).__er_ready)
      .map((payload) => (payload as { __er_document?: string }).__er_document);
    expect(names.length).toBeGreaterThan(1);
    expect(typeof names[0]).toBe("string");
    expect(new Set(names).size).toBe(1);
  });
});

describe("frame script pin card", () => {
  it("keeps the Delete click when pins sync between mousedown and mouseup", async () => {
    await pressAt("[data-er-pin-delete=\"ann-1\"]");
    await sync([pin("ann-1", "edited", 100)]);
    await page.mouse.up();
    await page.waitForTimeout(50);
    expect(await reported()).toContainEqual({ __er_pin_delete: true, id: "ann-1" });
  });

  it("keeps the pin bubble click when pins sync between mousedown and mouseup", async () => {
    await page.click('[data-er-pin="ann-1"]');
    await page.waitForFunction((sel) => !document.querySelector(sel), CARD);
    await pressAt('[data-er-pin="ann-1"]');
    await sync([pin("ann-1", "edited", 100)]);
    await page.mouse.up();
    await page.waitForSelector(CARD, { timeout: 1000 });
    expect(await page.locator(CARD).textContent()).toContain("edited");
  });

  it("holds the card while pressed and renders the sync after release", async () => {
    const card = await page.$(CARD);
    await pressAt(CARD, 12, 8);
    await sync([pin("ann-1", "edited", 100), pin("ann-2", "second", 300)]);
    expect(await card?.evaluate((el) => el.isConnected)).toBe(true);
    expect(await page.locator('[data-er-pin="ann-2"]').count()).toBe(0);
    await page.mouse.up();
    await page.waitForTimeout(50);
    expect(await page.locator('[data-er-pin="ann-2"]').count()).toBe(1);
    expect(await page.locator(CARD).textContent()).toContain("edited");
  });

  it("renders the held sync when the window loses focus", async () => {
    await pressAt(CARD, 12, 8);
    await sync([pin("ann-1", "first", 100), pin("ann-2", "second", 300)]);
    await page.evaluate(() => window.dispatchEvent(new Event("blur")));
    await page.waitForTimeout(50);
    expect(await page.locator('[data-er-pin="ann-2"]').count()).toBe(1);
    await page.mouse.up();
  });

  it("does not hold renders for a right-button press on the card", async () => {
    await pressAt(CARD, 12, 8, "right");
    await sync([pin("ann-1", "first", 100), pin("ann-2", "second", 300)]);
    expect(await page.locator('[data-er-pin="ann-2"]').count()).toBe(1);
    await page.mouse.up({ button: "right" });
  });

  it("renders the held sync when a context menu opens", async () => {
    await pressAt(CARD, 12, 8);
    await sync([pin("ann-1", "first", 100), pin("ann-2", "second", 300)]);
    await page.evaluate(() => document.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true })));
    await page.waitForTimeout(50);
    expect(await page.locator('[data-er-pin="ann-2"]').count()).toBe(1);
    await page.mouse.up();
  });
});

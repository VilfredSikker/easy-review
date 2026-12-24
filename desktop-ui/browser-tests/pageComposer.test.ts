import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const root = new URL("..", import.meta.url).pathname;

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await createServer({
    root,
    configFile: `${root}vite.config.ts`,
    logLevel: "silent",
    server: { port: 0, strictPort: false, hmr: false },
  });
  await server.listen();
  browser = await chromium.launch({ headless: true });
}, 60_000);

afterAll(async () => {
  await browser?.close();
  await server?.close();
});

beforeEach(async () => {
  await page?.close();
  page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
  const { port } = server.httpServer!.address() as { port: number };
  await page.goto(`http://localhost:${port}/browser-tests/pinDeleteBar/index.html`);
  await page.waitForFunction(() => "harnessReady" in window, null, { timeout: 30_000 });
  await page.waitForFunction(() => document.querySelector('[data-testid="browser-toolbar"]') !== null);
}, 60_000);

interface Page {
  delivers: boolean;
  sent: Record<string, unknown>[];
}

const emit = (body: Record<string, unknown>, document = 1) =>
  page.evaluate(([value, doc]) => Reflect.get(window, "emitPage")(value, doc), [body, document] as const);
const sent = (key: string) =>
  page.evaluate((name) => (Reflect.get(window, "page") as Page).sent.filter((payload) => name in payload).length, key);
const delivers = (on: boolean) =>
  page.evaluate((value) => void ((Reflect.get(window, "page") as Page).delivers = value), on);
const ready = (document: number) => emit({ kind: "ready", href: "https://example.com/" }, document);

async function clickElement() {
  await emit({
    kind: "click",
    target: { selector: "button", rect: { left: 1, top: 2, width: 3, height: 4 }, element_context: null, dom_context_json: null },
  });
  await page.waitForTimeout(200);
}

async function annotate() {
  await page.evaluate(() =>
    Reflect.get(window, "push")("view", (view: { browser: { annotate_mode: boolean } }) => {
      view.browser.annotate_mode = true;
    }),
  );
  await ready(1);
  await page.waitForTimeout(400);
}

describe("the composer in the page", () => {
  it("opens for the next click after the host refused one", async () => {
    await annotate();
    await delivers(false);
    await clickElement();
    await delivers(true);
    await clickElement();
    expect(await sent("__er_show_composer")).toBe(1);
  }, 30_000);

  it("does not outlive its document", async () => {
    await annotate();
    await clickElement();
    expect(await sent("__er_show_composer")).toBe(1);
    const pins = await sent("__er_sync_pins");
    await ready(2);
    await page.waitForTimeout(200);
    expect(await sent("__er_sync_pins")).toBeGreaterThan(pins);
    expect(await sent("__er_show_composer")).toBe(1);
    await clickElement();
    expect(await sent("__er_show_composer")).toBe(2);
  }, 30_000);

  it("does not hold back clicks after its tab was left", async () => {
    await annotate();
    const show = (active: number) =>
      page.evaluate((key) => {
        Reflect.get(window, "push")("tabs", (view: { tabs: { key: number }[]; active: number }) => {
          if (view.tabs.length === 1) view.tabs.push({ ...view.tabs[0], key: 2 });
          view.active = key;
        });
      }, active).then(() => page.waitForTimeout(300));
    await show(2);
    await show(1);
    await clickElement();
    expect(await sent("__er_show_composer")).toBe(1);
    await show(2);
    await show(1);
    await emit({ kind: "ready", href: "https://example.com/" });
    await clickElement();
    expect(await sent("__er_show_composer")).toBe(2);
  }, 30_000);

  it("is left alone while its own document finishes loading", async () => {
    await annotate();
    await clickElement();
    const pins = await sent("__er_sync_pins");
    await ready(1);
    await page.waitForTimeout(300);
    expect(await sent("__er_sync_pins")).toBe(pins);
  }, 30_000);
});

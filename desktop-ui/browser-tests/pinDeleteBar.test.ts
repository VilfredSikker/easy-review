import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const root = new URL("..", import.meta.url).pathname;
const BAR = '[data-testid="browser-pin-delete-confirm"]';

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

async function raiseBar() {
  await page.evaluate(() => Reflect.get(window, "emitPage")({ __er_pin_delete: true, id: "ann-1" }));
  await page.waitForSelector(BAR, { timeout: 2_000 });
}

async function push(kind: string, url?: string) {
  await page.evaluate(
    ([k, u]) => Reflect.get(window, "push")(k, (v: { browser?: { url: string } }) => {
      if (u && v.browser) v.browser.url = u;
    }),
    [kind, url ?? ""],
  );
  await page.waitForTimeout(200);
}

describe("pin delete confirm bar", () => {
  it("stays up when the tab strip is pushed with the same tab and page", async () => {
    await raiseBar();
    await push("tabs");
    expect(await page.locator(BAR).count()).toBe(1);
  }, 30_000);

  it("stays up when the tab's view is pushed with the same page", async () => {
    await raiseBar();
    await push("view");
    expect(await page.locator(BAR).count()).toBe(1);
  }, 30_000);

  it("drops when the page changes", async () => {
    await raiseBar();
    await push("view", "https://example.com/other");
    expect(await page.locator(BAR).count()).toBe(0);
  }, 30_000);
});

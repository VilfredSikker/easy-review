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
    configFile: `${root}vite.base.ts`,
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
  await page.goto(`http://localhost:${port}/browser-tests/arenaLauncher/index.html`);
  await page.waitForFunction(() => "harnessReady" in window, null, { timeout: 30_000 });
}, 60_000);

const round = (n: number) => page.locator('[aria-label="Arena rounds"] button', { hasText: String(n) });

describe("the arena launcher while it stays open", () => {
  it("keeps the reviewer's choices when the preset moves", async () => {
    await expect(round(3).getAttribute("aria-pressed")).resolves.toBe("true");
    await round(2).click();
    await expect(round(2).getAttribute("aria-pressed")).resolves.toBe("true");
    await page.evaluate(() => (Reflect.get(window, "movePreset") as () => void)());
    await page.waitForTimeout(50);
    expect(await round(2).getAttribute("aria-pressed")).toBe("true");
    expect(await round(3).getAttribute("aria-pressed")).toBe("false");
  }, 30_000);
});

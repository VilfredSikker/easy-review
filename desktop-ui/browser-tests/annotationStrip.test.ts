import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";
import { harnessHtml } from "./harnessHtml";

const root = new URL("..", import.meta.url).pathname;

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await createServer({
    root,
    configFile: `${root}vite.config.ts`,
    plugins: [harnessHtml(root)],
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
  await page.goto(`http://localhost:${port}/browser-tests/annotationStrip/index.html`);
  await page.waitForFunction(() => "harnessReady" in window, null, { timeout: 30_000 });
}, 60_000);

const exited = () => page.evaluate(() => Reflect.get(window, "exited") as number[]);
const shown = (id: string) => page.locator(`[data-testid="${id}"]`).count();

describe("the annotation strip under the shell's keyboard handler", () => {
  it("says the page can fake a selection where its input is not isolated", async () => {
    const note = page.locator('[data-testid="strip-not-isolated"]');
    expect(await note.count()).toBe(1);
    expect(await note.textContent()).toContain("the page can see and fake your selections");
  });

  it("collapses on one Escape in the note field and stays in annotate mode", async () => {
    await page.locator('[data-testid="strip-note"]').focus();
    await page.keyboard.type("Label is cut off");
    await page.keyboard.press("Escape");
    await page.waitForTimeout(50);
    expect(await shown("strip-note")).toBe(0);
    expect(await shown("strip-expand")).toBe(1);
    expect(await exited()).toEqual([]);
    await page.locator('[data-testid="strip-expand"]').click();
    await expect(page.locator('[data-testid="strip-note"]').inputValue()).resolves.toBe("Label is cut off");
  }, 30_000);

  it("answers Keep on one Escape at the Replace prompt and leaves the draft open", async () => {
    await page.evaluate(() => (Reflect.get(window, "askReplace") as () => Promise<unknown>)());
    expect(await shown("strip-replace")).toBe(1);
    await page.locator('[data-testid="strip-note"]').focus();
    await page.keyboard.press("Escape");
    await page.waitForTimeout(50);
    expect(await shown("strip-replace")).toBe(0);
    expect(await shown("strip-note")).toBe(1);
    expect(await exited()).toEqual([]);
    expect(await page.evaluate(() => Reflect.get(window, "cleared") as number[])).toEqual([3]);
  }, 30_000);
});

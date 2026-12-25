import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const root = new URL("..", import.meta.url).pathname;

interface Frame {
  selected: string | null;
  tourEmpty: boolean;
  flatDiff: boolean;
}

interface Harness {
  frames: Frame[];
  mode(): string;
  hold(): void;
  refuse(): void;
  release(): void;
}

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await createServer({
    root,
    configFile: `${root}vite.config.ts`,
    cacheDir: join(tmpdir(), "er-review-pages-vite"),
    logLevel: "silent",
    server: { port: 0, strictPort: false, hmr: false },
    optimizeDeps: { entries: ["browser-tests/reviewPages/index.html", "src/lib/highlightWorker.ts"] },
  });
  await server.listen();
  browser = await chromium.launch({ headless: true });
}, 60_000);

afterAll(async () => {
  await browser?.close();
  await server?.close();
});

afterEach(async () => {
  await page?.close();
});

async function open() {
  page = await browser.newPage({ viewport: { width: 1200, height: 700 } });
  const { port } = server.httpServer!.address() as { port: number };
  await page.goto(`http://localhost:${port}/browser-tests/reviewPages/index.html`);
  await page.waitForFunction(() => "harness" in window, null, { timeout: 30_000 });
  await page.locator("[data-row-idx]").first().waitFor({ timeout: 10_000 });
}

const drive = async <R>(run: (h: Harness) => R): Promise<R> =>
  (await page.evaluateHandle(() => Reflect.get(window, "harness") as Harness)).evaluate(run as (h: unknown) => R) as Promise<R>;

async function frames(): Promise<Frame[]> {
  return drive((h) => h.frames.splice(0));
}

async function settle() {
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
}

async function press(key: string) {
  await page.keyboard.press(key);
  await settle();
}

async function landOn(key: string, target: "tour" | "diff") {
  await drive((h) => {
    h.hold();
    window.addEventListener("keydown", () => void h.frames.splice(0), { capture: true, once: true });
  });
  await press(key);
  await page.waitForTimeout(150);
  const held = await frames();
  await drive((h) => h.release());
  await page.locator(`[data-testid="view-tab-${target}"][aria-selected="true"]`).waitFor({ timeout: 5_000 });
  await page.waitForFunction(
    (t) => {
      const shown = (s: string) => document.querySelector(s)?.checkVisibility({ visibilityProperty: true }) ?? false;
      return t === "tour" ? shown('[data-testid="tour-empty"]') : shown("[data-row-idx]");
    },
    target,
    { timeout: 5_000 },
  );
  await settle();
  return [...held, ...(await frames())];
}

function wrongPage(seen: Frame[], target: "tour" | "diff"): Frame[] {
  return seen.filter((f) => (target === "tour" ? f.flatDiff : f.tourEmpty) || (f.selected !== null && f.selected !== target));
}

describe("switching between the review pages", () => {
  it("shows the Diff, not the Tour, from the Overview after a Tour", async () => {
    await open();
    await landOn("2", "tour");
    await press("1");
    const seen = await landOn("3", "diff");
    expect(seen.length).toBeGreaterThan(0);
    expect(wrongPage(seen, "diff")).toEqual([]);
  }, 40_000);

  it("shows the Tour, not the Diff, from the Overview after a Diff", async () => {
    await open();
    await landOn("3", "diff");
    await press("1");
    const seen = await landOn("2", "tour");
    expect(wrongPage(seen, "tour")).toEqual([]);
  }, 40_000);

  it("names the asked page at once when going straight from Diff to Tour", async () => {
    await open();
    await landOn("3", "diff");
    const seen = await landOn("2", "tour");
    expect(wrongPage(seen, "tour")).toEqual([]);
  }, 40_000);

  it("goes from Overview to Diff without waiting when the engine is already on the diff", async () => {
    await open();
    await press("1");
    await drive((h) => h.hold());
    await frames();
    await press("3");
    const seen = await frames();
    expect(seen.at(-1)).toEqual({ selected: "diff", tourEmpty: false, flatDiff: true });
    await drive((h) => h.release());
  }, 40_000);

  it("falls back to the painted page when the switch is refused", async () => {
    await open();
    await drive((h) => h.refuse());
    await press("2");
    await page.locator('[data-testid="view-tab-diff"][aria-selected="true"]').waitFor({ timeout: 5_000 });
    await page.locator("[data-row-idx]").first().waitFor({ timeout: 5_000 });
    expect(await page.locator('[data-testid="review-layer-waiting"]').count()).toBe(0);
  }, 40_000);
});

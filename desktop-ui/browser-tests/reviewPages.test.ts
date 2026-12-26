import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import type { FakeControl } from "./app/fakeBackend";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";

interface Frame {
  selected: string | null;
  tourEmpty: boolean;
  flatDiff: boolean;
}

let server: DistServer;
let browser: Browser;
let app: AppPage;
let page: Page;

beforeAll(async () => {
  server = serveDist(builtDist());
  browser = await chromium.launch({ headless: true });
}, 300_000);

afterAll(async () => {
  await browser?.close();
  await server?.stop();
});

afterEach(async () => {
  await page?.close();
});

function watchFrames(): void {
  const seen: Frame[] = [];
  const visible = (selector: string) => {
    const el = document.querySelector(selector);
    if (!(el instanceof HTMLElement)) return false;
    return el.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions);
  };
  const watch = () => {
    seen.push({
      selected: document.querySelector('[data-testid^="view-tab-"][aria-selected="true"]')?.getAttribute("data-testid")?.slice(9) ?? null,
      tourEmpty: visible('[data-testid="tour-empty"]'),
      flatDiff: visible("[data-row-idx]"),
    });
    requestAnimationFrame(watch);
  };
  requestAnimationFrame(watch);
  Object.assign(window, { __frames: seen });
}

async function open() {
  app = await openApp(browser, server, "/", {
    scenario: { files: 1, lines: 1, tabs: 1, noTour: true },
    init: (p) => p.addInitScript(watchFrames),
  });
  page = app.page;
  await page.waitForURL(server.url("/pr/1/overview"));
  await page.locator('[data-testid="view-tab-overview"][aria-selected="true"]').waitFor({ timeout: 10_000 });
}

async function drive(name: keyof FakeControl) {
  await page.evaluate((n) => (Reflect.get(window, "__fakeControl") as FakeControl)[n](), name);
}

async function frames(): Promise<Frame[]> {
  return page.evaluate(() => (Reflect.get(window, "__frames") as Frame[]).splice(0));
}

async function settle() {
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
}

async function press(key: string) {
  await page.keyboard.press(key);
  await settle();
}

async function landOn(key: string, target: "tour" | "diff") {
  await drive("hold");
  await page.evaluate(() => {
    window.addEventListener("keydown", () => void (Reflect.get(window, "__frames") as Frame[]).splice(0), { capture: true, once: true });
  });
  await press(key);
  await page.waitForTimeout(150);
  const held = await frames();
  await drive("release");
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
    expect(app.errors).toEqual([]);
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
    await landOn("3", "diff");
    await press("1");
    await drive("hold");
    await frames();
    await press("3");
    const seen = await frames();
    expect(seen.at(-1)).toEqual({ selected: "diff", tourEmpty: false, flatDiff: true });
    await drive("release");
  }, 40_000);

  it("falls back to the painted page when the switch is refused", async () => {
    await open();
    await drive("refuse");
    await press("2");
    await page.locator('[data-testid="view-tab-diff"][aria-selected="true"]').waitFor({ timeout: 5_000 });
    await page.locator("[data-row-idx]").first().waitFor({ timeout: 5_000 });
    expect(await page.locator('[data-testid="review-layer-waiting"]').count()).toBe(0);
  }, 40_000);

  it("keeps the URL on the page the review block shows, with no history step", async () => {
    await open();
    const before = await page.evaluate(() => history.length);
    await landOn("2", "tour");
    await page.waitForURL(server.url("/pr/1/tour"));
    await landOn("3", "diff");
    await page.waitForURL(server.url("/pr/1/diff"));
    expect(await page.evaluate(() => history.length)).toBe(before);
  }, 40_000);
});

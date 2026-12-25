import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";
import { installFakeBackend, type FakeBackend } from "./pages/fakeBackend";

const root = new URL("..", import.meta.url).pathname;

interface Frame {
  path: string;
  tour: boolean;
  diff: boolean;
}

let server: ViteDevServer;
let browser: Browser;
let page: Page;
let errors: string[] = [];

beforeAll(async () => {
  server = await createServer({
    root,
    configFile: `${root}vite.config.ts`,
    cacheDir: join(tmpdir(), "er-pages-vite"),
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

afterEach(async () => {
  await page?.close();
});

function url(path: string): string {
  const { port } = server.httpServer!.address() as { port: number };
  return `http://localhost:${port}${path}`;
}

async function open(path: string) {
  errors = [];
  page = await browser.newPage({ viewport: { width: 1200, height: 700 } });
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript(installFakeBackend, { files: 18, lines: 40 });
  await page.addInitScript(() => {
    const frames: { path: string; tour: boolean; diff: boolean }[] = [];
    const shown = (selector: string) => {
      const el = document.querySelector(selector);
      return el instanceof HTMLElement && el.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions);
    };
    const watch = () => {
      frames.push({
        path: location.pathname,
        tour: shown('[data-testid="pr-view-tour"] .tour-rail') || shown('[data-testid="pr-page-tour"]'),
        diff: shown('[data-testid="pr-view-diff"] [data-row-idx]') || shown('[data-testid="pr-page-diff"]'),
      });
      requestAnimationFrame(watch);
    };
    requestAnimationFrame(watch);
    Reflect.set(window, "__frames", frames);
  });
  await page.goto(url(path));
}

const backend = () => page.evaluate(() => Reflect.get(window, "__fakeBackend") as FakeBackend);

async function shows(target: "tour" | "diff") {
  const selector = target === "tour" ? '[data-testid="pr-view-tour"] .tour-rail' : '[data-testid="pr-view-diff"] [data-row-idx]';
  await page.waitForFunction(
    (s) => document.querySelector(s)?.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions) ?? false,
    selector,
    { timeout: 15_000 },
  );
}

async function switchTo(target: "tour" | "diff"): Promise<Frame[]> {
  const mark = await page.evaluate((t) => {
    const frames = Reflect.get(window, "__frames") as unknown[];
    const at = frames.length;
    document.querySelector<HTMLAnchorElement>(`[data-testid="preview-link-${t}"]`)!.click();
    return at;
  }, target);
  await shows(target);
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  return page.evaluate((at) => (Reflect.get(window, "__frames") as Frame[]).slice(at), mark);
}

const scroller = (target: "tour" | "diff") => `[data-testid="pr-view-${target}"] .vscroll`;

async function scrollTo(target: "tour" | "diff", top: number): Promise<number> {
  const at = await page.evaluate(([s, y]) => {
    const el = document.querySelector(s as string)!;
    el.scrollTop = y as number;
    el.dispatchEvent(new Event("scroll"));
    return el.scrollTop;
  }, [scroller(target), top] as const);
  await page.waitForTimeout(300);
  return at;
}

const scrollTop = (target: "tour" | "diff") => page.evaluate((s) => document.querySelector(s)!.scrollTop, scroller(target));

function framesBeforeTarget(frames: Frame[], target: "tour" | "diff"): number {
  const first = frames.findIndex((f) => f[target] && !f[target === "tour" ? "diff" : "tour"]);
  return first < 0 ? frames.length : first;
}

describe("the SvelteKit preview pages", () => {
  it("renders the Tour when /pr/<tab>/tour is loaded directly", async () => {
    await open("/pr/1/tour");
    await shows("tour");
    expect(await page.locator('[data-testid="pr-page-tour"]').textContent()).toContain("2 pillars");
    expect(errors).toEqual([]);
  }, 60_000);

  it("switches between Tour and Diff in the first frame, without a refetch or set_mode", async () => {
    await open("/pr/1/tour");
    await shows("tour");
    await switchTo("diff");
    await switchTo("tour");
    const before = (await backend()).requests.length;
    const late: number[] = [];
    const wrong: Frame[] = [];
    const shownBefore: Frame[] = [];
    for (let i = 0; i < 20; i++) {
      const target = i % 2 === 0 ? "diff" : "tour";
      const other = target === "tour" ? "diff" : "tour";
      const frames = await switchTo(target);
      const first = framesBeforeTarget(frames, target);
      late.push(first);
      wrong.push(...frames.slice(first).filter((f) => f[other]));
      shownBefore.push(...frames.slice(0, first));
    }
    const during = (await backend()).requests.slice(before);
    const refetched = during.filter((r) => r.cmd === "er_fetch" && r.kinds.some((k) => ["diff", "hunks", "annotations"].includes(k)));
    const setMode = during.filter((r) => r.command === "set_diff_mode");
    console.info(JSON.stringify({ p3_frames_before_target: late, p3_max: Math.max(...late), p3_before: shownBefore, p4_refetch: refetched.length, p4_set_mode: setMode.length }));
    expect(Math.max(...late)).toBeLessThanOrEqual(1);
    expect(wrong).toEqual([]);
    expect(refetched).toEqual([]);
    expect(setMode).toEqual([]);
    expect(errors).toEqual([]);
  }, 120_000);

  it("keeps each page's scroll offset across a switch", async () => {
    await open("/pr/1/diff");
    await shows("diff");
    const diffAt = await scrollTo("diff", 2400);
    await switchTo("tour");
    const tourAt = await scrollTo("tour", 1700);
    await switchTo("diff");
    const diffBack = await scrollTop("diff");
    await switchTo("tour");
    const tourBack = await scrollTop("tour");
    console.info(JSON.stringify({ p5_diff: [diffAt, diffBack], p5_tour: [tourAt, tourBack] }));
    expect(diffAt).toBeGreaterThan(1000);
    expect(tourAt).toBeGreaterThan(1000);
    expect(Math.abs(diffBack - diffAt)).toBeLessThanOrEqual(2);
    expect(Math.abs(tourBack - tourAt)).toBeLessThanOrEqual(2);
  }, 60_000);

  it("goes back from the Diff to the Tour", async () => {
    await open("/pr/1/tour");
    await shows("tour");
    await switchTo("diff");
    await page.goBack();
    await shows("tour");
    expect(new URL(page.url()).pathname).toBe("/pr/1/tour");
    await page.goForward();
    await shows("diff");
    expect(new URL(page.url()).pathname).toBe("/pr/1/diff");
  }, 60_000);

  it("says a tab that is not open is not open", async () => {
    await open("/pr/99/tour");
    await page.locator('[data-testid="tab-not-open"]').waitFor({ timeout: 15_000 });
    expect(await page.locator('[data-testid="tab-not-open"]').textContent()).toContain("Tab 99 is not open");
    expect(errors).toEqual([]);
  }, 60_000);

  it("still draws today's app at the root", async () => {
    await open("/");
    await page.locator('[data-testid="top-bar"]').waitFor({ timeout: 15_000 });
    await page.locator("[data-row-idx]").first().waitFor({ timeout: 15_000 });
    expect(await page.locator('[data-testid="pr-preview"]').count()).toBe(0);
    expect(errors).toEqual([]);
  }, 60_000);
});

import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, tourModeSendCount, type AppPage, type DistServer } from "./app/harness";
import type { FakeScenario } from "./app/fakeBackend";

type Shown = "overview" | "tour" | "diff" | "state";

let server: DistServer;
let browser: Browser;
let app: AppPage;
let page: Page;

beforeAll(async () => {
  server = serveDist(builtDist());
  browser = await chromium.launch({ headless: true });
}, 300_000);

afterAll(async () => {
  expect(tourModeSendCount()).toBe(0);
  await browser?.close();
  await server?.stop();
});

afterEach(async () => {
  await page?.close();
});

function watchFrames(): void {
  const seen: string[][] = [];
  const visible = (selector: string) => {
    for (const el of document.querySelectorAll(selector)) {
      if ((el as HTMLElement).checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions)) return true;
    }
    return false;
  };
  const watch = () => {
    const shown: string[] = [];
    if (visible('[data-testid="overview-view"]')) shown.push("overview");
    if (visible('[data-list="tour"] [data-row-idx]')) shown.push("tour");
    if (visible('[data-list="diff"] [data-row-idx]')) shown.push("diff");
    if (visible('[data-testid="tour-page-state"]')) shown.push("state");
    seen.push(shown);
    requestAnimationFrame(watch);
  };
  requestAnimationFrame(watch);
  Object.assign(window, { __frames: seen });
}

const SCENARIO: FakeScenario = { files: 30, lines: 4, tabs: 1 };

async function open(path: string, scenario: FakeScenario = SCENARIO) {
  app = await openApp(browser, server, path, { scenario, init: (p) => p.addInitScript(watchFrames) });
  page = app.page;
}

const pathname = () => new URL(page.url()).pathname;

async function lands(path: string) {
  await page.waitForFunction((p) => location.pathname === p, path, { timeout: 15_000 });
}

async function shows(what: Shown) {
  const selector = {
    overview: '[data-testid="overview-view"]',
    tour: '[data-list="tour"] [data-row-idx]',
    diff: '[data-list="diff"] [data-row-idx]',
    state: '[data-testid="tour-page-state"]',
  }[what];
  await page.waitForFunction(
    (s) => {
      for (const el of document.querySelectorAll(s)) {
        if ((el as HTMLElement).checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions)) return true;
      }
      return false;
    },
    selector,
    { timeout: 30_000 },
  );
}

const settle = () => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

async function framesAfter(key: string, target: Shown): Promise<string[][]> {
  await page.evaluate(() => void (Reflect.get(window, "__frames") as string[][]).splice(0));
  await page.keyboard.press(key);
  await shows(target);
  await settle();
  return page.evaluate(() => (Reflect.get(window, "__frames") as string[][]).splice(0));
}

function wrongFrames(frames: string[][], from: Shown, to: Shown): string[][] {
  return frames.filter((shown) => shown.some((s) => s !== from && s !== to));
}

describe("review pages from the Overview", () => {
  for (const before of ["tour", "diff"] as const) {
    for (const [target, key] of [["tour", "2"], ["diff", "3"]] as const) {
      it(`shows no other page on key ${key} after the tab was on the ${before}`, async () => {
        await open(`/pr/1/${before}`);
        await shows(before);
        expect(await framesAfter("1", "overview").then((f) => wrongFrames(f, before, "overview"))).toEqual([]);
        await lands("/pr/1/overview");
        const frames = await framesAfter(key, target);
        expect(pathname()).toBe(`/pr/1/${target}`);
        expect(wrongFrames(frames, "overview", target)).toEqual([]);
        expect(frames.at(-1)).toEqual([target]);
        expect(app.errors).toEqual([]);
      }, 60_000);
    }
  }

  it("pushes one history entry per page switch, and none for the page already shown", async () => {
    await open("/pr/1/overview");
    await shows("overview");
    const start = await page.evaluate(() => history.length);
    await framesAfter("3", "diff");
    await framesAfter("2", "tour");
    await page.keyboard.press("2");
    await settle();
    await framesAfter("1", "overview");
    expect(await page.evaluate(() => history.length)).toBe(start + 3);
    await page.goBack();
    await lands("/pr/1/tour");
    await page.goBack();
    await lands("/pr/1/diff");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens a pillar from the Overview as a Tour link with a ?pillar= query", async () => {
    await open("/pr/1/overview");
    await shows("overview");
    const row = page.locator('[data-testid="overview-tour-row"]').first();
    expect(await row.getAttribute("href")).toMatch(/\/pr\/1\/tour\?pillar=p-posting$/);
    await row.click();
    await shows("tour");
    expect(pathname()).toBe("/pr/1/tour");
    expect((await app.backend()).sent.filter((c) => c.kind === "set_diff_mode")).toEqual([]);
    expect(app.errors).toEqual([]);
  }, 60_000);

  for (const warm of [false, true]) {
    it(`puts a later pillar's header at the top of the ${warm ? "visited" : "fresh"} Tour list`, async () => {
      await open(warm ? "/pr/1/tour" : "/pr/1/overview", { files: 30, lines: 50, tabs: 1 });
      if (warm) {
        await shows("tour");
        await framesAfter("1", "overview");
      }
      await shows("overview");
      const row = page.locator('[data-testid="overview-tour-row"]').nth(1);
      expect(await row.getAttribute("href")).toMatch(/\/pr\/1\/tour\?pillar=p-balance$/);
      await row.click();
      await shows("tour");
      await page.waitForTimeout(500);
      await settle();
      const offset = await page.evaluate(() => {
        const list = document.querySelector('[data-list="tour"]')!;
        const view = list.querySelector(".vscroll")!;
        const head = [...list.querySelectorAll(".pillar-row")].find((el) => el.querySelector("h2")?.textContent?.trim() === "Balances");
        return head ? Math.round(head.getBoundingClientRect().top - view.getBoundingClientRect().top) : null;
      });
      expect(offset).not.toBeNull();
      expect(Math.abs(offset!)).toBeLessThanOrEqual(60);
      const away = await page.evaluate(() => {
        const view = document.querySelector('[data-list="tour"] .vscroll')!;
        view.scrollTop -= 3_000;
        return Math.round(view.scrollTop);
      });
      await page.waitForTimeout(500);
      await settle();
      const now = await page.evaluate(() => Math.round(document.querySelector('[data-list="tour"] .vscroll')!.scrollTop));
      expect(Math.abs(now - away)).toBeLessThanOrEqual(60);
      expect(app.errors).toEqual([]);
    }, 60_000);
  }

  it("draws the page tabs as links to each page", async () => {
    await open("/pr/1/overview");
    await shows("overview");
    for (const [id, path] of [["overview", "/pr/1/overview"], ["tour", "/pr/1/tour"], ["diff", "/pr/1/diff"]]) {
      expect(await page.locator(`a[data-testid="view-tab-${id}"]`).getAttribute("href")).toBe(path);
    }
    await page.locator('[data-testid="view-tab-diff"]').click();
    await shows("diff");
    expect(pathname()).toBe("/pr/1/diff");
  }, 60_000);
});

describe("the Tour page's states", () => {
  it("shows the source state, not a list, for a tab on its unstaged changes", async () => {
    await open("/pr/1/tour", { ...SCENARIO, unstagedTabs: [1] });
    await page.locator('[data-testid="tour-source"]').waitFor({ timeout: 15_000 });
    expect(await page.locator('[data-list="tour"]').count()).toBe(0);
    expect((await app.backend()).sent.filter((c) => c.kind === "set_diff_mode")).toEqual([]);
    await page.getByRole("button", { name: "Show the branch diff" }).click();
    await shows("tour");
    expect((await app.backend()).sent.filter((c) => c.kind === "set_diff_mode").map((c) => c.mode)).toEqual(["branch"]);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("shows the empty state for a tab with no tour", async () => {
    await open("/pr/1/tour", { ...SCENARIO, noTour: true });
    await page.locator('[data-testid="tour-empty"]').waitFor({ timeout: 15_000 });
    expect(await page.locator('[data-list="tour"]').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  describe("with the Tour switched off", () => {
    const OFF: FakeScenario = { ...SCENARIO, tourOff: true };

    it("has no Tour tab and key 2 does nothing", async () => {
      await open("/pr/1/overview", OFF);
      await shows("overview");
      await page.locator('[data-testid="view-tab-diff"]').waitFor();
      await page.waitForFunction(() => document.querySelector('[data-testid="view-tab-tour"]') === null, null, { timeout: 5_000 });
      await page.keyboard.press("2");
      await page.waitForTimeout(300);
      expect(pathname()).toBe("/pr/1/overview");
      expect(await page.locator('[data-list="tour"]').count()).toBe(0);
      expect(app.errors).toEqual([]);
    }, 60_000);

    it("lists no Tour page in the palette", async () => {
      await open("/pr/1/overview", OFF);
      await shows("overview");
      await page.waitForFunction(() => document.querySelector('[data-testid="view-tab-tour"]') === null, null, { timeout: 5_000 });
      await page.keyboard.press("Control+k");
      await page.getByRole("option", { name: /Navigate/ }).click();
      await page.getByTestId("palette-crumb").waitFor();
      const labels = await page.getByRole("option").allTextContents();
      expect(labels.some((l) => /Diff/.test(l))).toBe(true);
      expect(labels.some((l) => /Overview/.test(l))).toBe(true);
      expect(labels.some((l) => /Tour/.test(l))).toBe(false);
      expect(app.errors).toEqual([]);
    }, 60_000);

    it("shows the off state at /pr/<tab>/tour", async () => {
      await open("/pr/1/tour", OFF);
      await page.locator('[data-testid="tour-off"]').waitFor({ timeout: 15_000 });
      expect(await page.locator('[data-list="tour"]').count()).toBe(0);
      expect(await page.getByRole("link", { name: "Go to Diff" }).getAttribute("href")).toBe("/pr/1/diff");
      expect(app.errors).toEqual([]);
    }, 60_000);
  });
});

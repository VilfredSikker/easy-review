import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";

type Kind = "tour" | "diff";

interface Frame {
  t: number;
  path: string;
  tour: boolean;
  diff: boolean;
}

interface Probe {
  frames: Frame[];
  keys: number[];
  mounts: Record<Kind, number>;
  longTasks: { start: number; duration: number }[];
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

function installProbe(): void {
  const probe: Probe = { frames: [], keys: [], mounts: { tour: 0, diff: 0 }, longTasks: [] };
  const rows = (kind: string) => {
    for (const row of document.querySelectorAll(`[data-list="${kind}"] [data-row-idx]`)) {
      if ((row as HTMLElement).checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions)) return true;
    }
    return false;
  };
  const watch = (t: number) => {
    probe.frames.push({ t, path: location.pathname, tour: rows("tour"), diff: rows("diff") });
    requestAnimationFrame(watch);
  };
  requestAnimationFrame(watch);
  window.addEventListener("keydown", () => probe.keys.push(performance.now()), { capture: true });
  new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (!(node instanceof Element)) continue;
        for (const list of [node, ...node.querySelectorAll("[data-list]")]) {
          const kind = list.getAttribute("data-list");
          if (kind === "tour" || kind === "diff") probe.mounts[kind] += 1;
        }
      }
    }
  }).observe(document, { childList: true, subtree: true });
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) probe.longTasks.push({ start: entry.startTime, duration: entry.duration });
  }).observe({ type: "longtask", buffered: true });
  Reflect.set(window, "__probe", probe);
}

async function open(path: string) {
  app = await openApp(browser, server, path, { init: (p) => p.addInitScript(installProbe) });
  page = app.page;
}

const probe = () => page.evaluate(() => Reflect.get(window, "__probe") as Probe);

async function shows(kind: Kind) {
  await page.waitForFunction(
    (k) => {
      for (const row of document.querySelectorAll(`[data-list="${k}"] [data-row-idx]`)) {
        if ((row as HTMLElement).checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions)) return true;
      }
      return false;
    },
    kind,
    { timeout: 30_000 },
  );
}

const settle = () => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

interface Switch {
  frames: number;
  ms: number;
  wrong: number;
  longTasks: number;
  hiddenKeys: number;
  shownKeys: number;
}

async function press(kind: Kind): Promise<Switch> {
  const at = (await probe()).frames.length;
  await page.keyboard.press(kind === "tour" ? "2" : "3");
  await shows(kind);
  await settle();
  const other: Kind = kind === "tour" ? "diff" : "tour";
  return page.evaluate(
    ([from, k, o]) => {
      const p = Reflect.get(window, "__probe") as Probe;
      const key = p.keys[p.keys.length - 1];
      const after = p.frames.slice(from as number).filter((f) => f.t >= key);
      const first = after.findIndex((f) => f[k as Kind] && !f[o as Kind]);
      const held = (layer: string) => Number(document.querySelector(`[data-testid="pr-view-${layer}"]`)?.getAttribute("data-keys-held"));
      return {
        frames: first < 0 ? after.length : first + 1,
        ms: first < 0 ? Number.POSITIVE_INFINITY : after[first].t - key,
        wrong: after.filter((f) => f[o as Kind]).length,
        longTasks: p.longTasks.filter((t) => t.start >= key && t.start <= (after[first]?.t ?? Number.POSITIVE_INFINITY) && t.duration > 50).length,
        hiddenKeys: held(o as string),
        shownKeys: held(k as string),
      };
    },
    [at, kind, other] as const,
  );
}

function p95(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * 0.95) - 1)];
}

const scroller = (kind: Kind) => `[data-list="${kind}"] .vscroll`;

async function scrollTo(kind: Kind, top: number): Promise<number> {
  const at = await page.evaluate(([s, y]) => {
    const el = document.querySelector(s as string)!;
    el.scrollTop = y as number;
    el.dispatchEvent(new Event("scroll"));
    return el.scrollTop;
  }, [scroller(kind), top] as const);
  await page.waitForTimeout(300);
  return at;
}

const scrollTop = (kind: Kind) => page.evaluate((s) => document.querySelector(s)!.scrollTop, scroller(kind));

const pathname = () => new URL(page.url()).pathname;

async function lands(path: string) {
  await page.waitForFunction((p) => location.pathname === p, path, { timeout: 15_000 });
}

describe("the spike's Tour and Diff pages on the built app", () => {
  it("renders the Tour when /spike/pr/<tab>/tour is loaded directly", async () => {
    await open("/spike/pr/1/tour");
    await shows("tour");
    expect(await page.locator('[data-testid="pr-page-tour"]').textContent()).toContain("2 pillars");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("switches Tour and Diff by key with no refetch, no remount and nothing held by the hidden list", async () => {
    await open("/spike/pr/1/tour");
    await shows("tour");
    await press("diff");
    await press("tour");
    await page.waitForTimeout(500);
    const before = (await app.backend()).requests.length;
    const switches: Switch[] = [];
    for (let i = 0; i < 20; i++) switches.push(await press(i % 2 === 0 ? "diff" : "tour"));
    const during = (await app.backend()).requests.slice(before);
    const refetched = during.filter((r) => r.cmd === "er_fetch" && r.kinds.some((k) => ["diff", "hunks", "annotations"].includes(k)));
    const setMode = during.filter((r) => r.command === "set_diff_mode");
    const { mounts } = await probe();
    const ms = switches.map((s) => s.ms);
    console.info(JSON.stringify({
      c5_frames: switches.map((s) => s.frames),
      c5_ms: ms.map((m) => Math.round(m * 10) / 10),
      c5_p95_ms: p95(ms),
      c5_long_tasks: switches.reduce((n, s) => n + s.longTasks, 0),
      c5_hidden_keys: switches.map((s) => s.hiddenKeys),
      c5_shown_keys: switches.map((s) => s.shownKeys),
      c5_mounts: mounts,
      c5_refetch: refetched.length,
      c5_set_mode: setMode.length,
    }));
    expect(mounts).toEqual({ tour: 1, diff: 1 });
    expect(switches.map((s) => s.hiddenKeys)).toEqual(Array(20).fill(0));
    expect(switches.every((s) => s.shownKeys > 0)).toBe(true);
    expect(refetched).toEqual([]);
    expect(setMode).toEqual([]);
    expect(switches.map((s) => s.wrong)).toEqual(Array(20).fill(0));
    expect(Math.max(...switches.map((s) => s.frames))).toBeLessThanOrEqual(2);
    expect(p95(ms)).toBeLessThanOrEqual(50);
    expect(switches.reduce((n, s) => n + s.longTasks, 0)).toBe(0);
    expect(app.errors).toEqual([]);
  }, 180_000);

  it("keeps each page's scroll offset across a switch", async () => {
    await open("/spike/pr/1/diff");
    await shows("diff");
    const diffAt = await scrollTo("diff", 24_000);
    await press("tour");
    const tourAt = await scrollTo("tour", 17_000);
    await press("diff");
    const diffBack = await scrollTop("diff");
    await press("tour");
    const tourBack = await scrollTop("tour");
    console.info(JSON.stringify({ p5_diff: [diffAt, diffBack], p5_tour: [tourAt, tourBack] }));
    expect(diffAt).toBeGreaterThan(10_000);
    expect(tourAt).toBeGreaterThan(10_000);
    expect(Math.abs(diffBack - diffAt)).toBeLessThanOrEqual(2);
    expect(Math.abs(tourBack - tourAt)).toBeLessThanOrEqual(2);
  }, 60_000);

  it("goes back from the Diff to the Tour, and back twice after two pushes", async () => {
    await open("/spike/pr/1/tour");
    await shows("tour");
    await press("diff");
    await page.goBack();
    await shows("tour");
    expect(pathname()).toBe("/spike/pr/1/tour");
    await page.goForward();
    await shows("diff");
    expect(pathname()).toBe("/spike/pr/1/diff");
    await press("tour");
    await press("diff");
    await page.goBack();
    await lands("/spike/pr/1/tour");
    await page.goBack();
    await lands("/spike/pr/1/diff");
  }, 60_000);

  it("replaces the bare tab URL from afterNavigate and leaves no extra history entry", async () => {
    await open("/spike/pr/1/diff");
    await shows("diff");
    const length = await page.evaluate(() => history.length);
    await page.evaluate(() => {
      const link = document.createElement("a");
      link.href = "/spike/pr/1";
      document.body.append(link);
      link.click();
    });
    await lands("/spike/pr/1/tour");
    await shows("tour");
    expect(await page.evaluate(() => history.length)).toBe(length + 1);
    await page.goBack();
    await lands("/spike/pr/1/diff");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("selects the tab the URL names, and follows the tab the service selects", async () => {
    await open("/spike/pr/2/diff");
    await shows("diff");
    const selected = (await app.backend()).requests.filter((r) => r.command === "select_tab");
    expect(selected.length).toBe(1);
    expect((await app.backend()).active).toBe(2);
    expect(await page.locator('[data-list="diff"] [data-row-idx]').first().textContent()).toContain("invoices");
    await page.evaluate(() => (Reflect.get(window, "__fakeServiceSelect") as (key: number) => void)(1));
    await lands("/spike/pr/1/diff");
    await page.waitForFunction(() => document.querySelector('[data-list="diff"] [data-row-idx]')?.textContent?.includes("ledger") ?? false);
    expect((await app.backend()).requests.filter((r) => r.command === "select_tab").length).toBe(1);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("says a tab that is not open is not open", async () => {
    await open("/spike/pr/99/tour");
    await page.locator('[data-testid="tab-not-open"]').waitFor({ timeout: 15_000 });
    expect(await page.locator('[data-testid="tab-not-open"]').textContent()).toContain("Tab 99 is not open");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("still draws today's app at the root, opening a new tab on its Overview", async () => {
    await open("/");
    await page.locator('[data-testid="tab-strip"]').waitFor({ timeout: 15_000 });
    await page.getByText("Triage", { exact: true }).first().waitFor({ timeout: 15_000 });
    await page.keyboard.press("3");
    await page.locator("[data-row-idx]").first().waitFor({ timeout: 15_000 });
    expect(await page.locator('[data-testid="pr-preview"]').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type CDPSession, type Page } from "playwright";
import { builtDist, openApp, serveDist, tourModeSendCount, type AppPage, type DistServer } from "./app/harness";

type Kind = "tour" | "diff";

const TIMING_BUDGET = { p95Ms: 50, frames: 2, switchesOverFrames: 2, longTasks: 0 };
const ENFORCE_TIMINGS = process.env.ER_PERF_TIMINGS === "1";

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
  expect(tourModeSendCount()).toBe(0);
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

const held = (kind: Kind) =>
  page.evaluate((k) => Number(document.querySelector(`[data-list="${k}"]`)?.getAttribute("data-keys-held") ?? NaN), kind);

async function heldSettles(kind: Kind, count: number) {
  await page.waitForFunction(
    ([k, n]) => Number(document.querySelector(`[data-list="${k}"]`)?.getAttribute("data-keys-held")) === n,
    [kind, count] as const,
    { timeout: 5_000 },
  );
}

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
  await heldSettles(other, 0);
  return page.evaluate(
    ([from, k, o]) => {
      const p = Reflect.get(window, "__probe") as Probe;
      const key = p.keys[p.keys.length - 1];
      const after = p.frames.slice(from as number).filter((f) => f.t >= key);
      const first = after.findIndex((f) => f[k as Kind] && !f[o as Kind]);
      const keysOf = (list: string) => Number(document.querySelector(`[data-list="${list}"]`)?.getAttribute("data-keys-held"));
      return {
        frames: first < 0 ? after.length : first + 1,
        ms: first < 0 ? Number.POSITIVE_INFINITY : after[first].t - key,
        wrong: after.filter((f, i) => (f[k as Kind] && f[o as Kind]) || (first >= 0 && i > first && !f[k as Kind])).length,
        longTasks: p.longTasks.filter((t) => t.start >= key && t.start <= (after[first]?.t ?? Number.POSITIVE_INFINITY) && t.duration > 50).length,
        hiddenKeys: keysOf(o as string),
        shownKeys: keysOf(k as string),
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

const call = (name: string, ...args: unknown[]) =>
  page.evaluate(
    ([fn, rest]) => (Reflect.get(window, fn as string) as (...a: unknown[]) => void)(...(rest as unknown[])),
    [name, args] as const,
  );

async function heapUsed(cdp: CDPSession): Promise<number> {
  await cdp.send("HeapProfiler.collectGarbage");
  await page.waitForTimeout(200);
  await cdp.send("HeapProfiler.collectGarbage");
  const { metrics } = await cdp.send("Performance.getMetrics");
  return metrics.find((m) => m.name === "JSHeapUsedSize")?.value ?? NaN;
}

describe("the Tour and Diff pages on the built app", () => {
  it("renders the Tour when /pr/<tab>/tour is loaded directly", async () => {
    await open("/pr/1/tour");
    await shows("tour");
    expect(await page.locator('[data-testid="view-tab-tour"]').textContent()).toContain("2");
    expect(await page.locator('[data-list="diff"]').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("switches Tour and Diff by key with no refetch, no remount and nothing held by the hidden list", async () => {
    await open("/pr/1/tour");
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
    const timings = {
      p95Ms: p95(ms),
      switchesOverFrames: switches.filter((s) => s.frames > TIMING_BUDGET.frames).length,
      longTasks: switches.reduce((n, s) => n + s.longTasks, 0),
    };
    console.info(JSON.stringify({ perf_pages_timings: timings, budget: TIMING_BUDGET, enforced: ENFORCE_TIMINGS }));
    console.info(JSON.stringify({
      c5_frames: switches.map((s) => s.frames),
      c5_ms: ms.map((m) => Math.round(m * 10) / 10),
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
    expect(app.errors).toEqual([]);
    if (ENFORCE_TIMINGS) {
      expect(timings.p95Ms).toBeLessThanOrEqual(TIMING_BUDGET.p95Ms);
      expect(timings.switchesOverFrames).toBeLessThanOrEqual(TIMING_BUDGET.switchesOverFrames);
      expect(timings.longTasks).toBeLessThanOrEqual(TIMING_BUDGET.longTasks);
    }
  }, 180_000);

  it("leaves the Overview holding no hunks and no browser annotations after the Diff was shown", async () => {
    await open("/");
    await lands("/pr/1/overview");
    await page.locator('[data-testid="overview-view"]').waitFor();
    await page.keyboard.press("3");
    await shows("diff");
    await heldSettles("diff", 4);
    await page.keyboard.press("1");
    await page.locator('[data-testid="overview-view"]').waitFor();
    await heldSettles("diff", 0);
    expect(await page.locator('[data-list="diff"] [data-row-idx]').count()).toBeGreaterThan(0);
    await page.waitForTimeout(300);
    const before = (await app.backend()).requests.length;
    await call("__fakeServiceChange", "browser_annotations", 1);
    await call("__fakeServiceChange", "diff", 1);
    await page.waitForTimeout(500);
    const during = (await app.backend()).requests.slice(before);
    const fetched = during.filter((r) => r.cmd === "er_fetch").flatMap((r) => r.kinds);
    expect(fetched).toContain("diff");
    expect(fetched).not.toContain("hunks");
    expect(fetched).not.toContain("browser_annotations");
    expect(await held("diff")).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps each page's scroll offset across a switch", async () => {
    await open("/pr/1/diff");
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
    await open("/pr/1/tour");
    await shows("tour");
    await press("diff");
    await page.goBack();
    await shows("tour");
    expect(pathname()).toBe("/pr/1/tour");
    await page.goForward();
    await shows("diff");
    expect(pathname()).toBe("/pr/1/diff");
    await press("tour");
    await press("diff");
    await page.goBack();
    await lands("/pr/1/tour");
    await page.goBack();
    await lands("/pr/1/diff");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps the hidden list's heap within 1.6 times a single list's", async () => {
    await open("/");
    await lands("/pr/1/overview");
    await page.locator('[data-testid="overview-view"]').waitFor();
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Performance.enable");
    const none = await heapUsed(cdp);
    await page.keyboard.press("3");
    await shows("diff");
    await page.waitForTimeout(500);
    const one = await heapUsed(cdp);
    await page.keyboard.press("2");
    await shows("tour");
    await page.waitForTimeout(500);
    const two = await heapUsed(cdp);
    const ratio = (two - none) / (one - none);
    console.info(JSON.stringify({ heap_none: none, heap_one_list: one, heap_two_lists: two, heap_ratio: Math.round(ratio * 100) / 100 }));
    expect(one).toBeGreaterThan(none);
    expect(ratio).toBeLessThanOrEqual(1.6);
  }, 60_000);
});

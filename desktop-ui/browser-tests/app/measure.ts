import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { chromium, type Browser } from "playwright";
import { openApp, serveDist, type DistServer } from "./harness";

function installFirstRow(): void {
  Reflect.set(window, "__firstRow", (scope: string) => {
    for (const row of document.querySelectorAll(`${scope} [data-row-idx]`)) {
      if ((row as HTMLElement).checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions)) return row;
    }
    return null;
  });
}

type FirstRow = (scope: string) => Element | null;

export interface ColdStart {
  strip: number;
  firstRow: number;
  js: { files: number; gzip: number; joined: number; raw: number };
}

async function coldStart(browser: Browser, server: DistServer, path: string, scope: string): Promise<ColdStart> {
  const app = await openApp(browser, server, path, {
    init: async (page) => {
      await page.addInitScript(installFirstRow);
      await page.addInitScript((within: string) => {
        const seen: Record<string, number> = {};
        const firstRow = Reflect.get(window, "__firstRow") as FirstRow;
        const watch = () => {
          if (seen.strip === undefined && document.querySelector('[data-testid="tab-strip"], [data-testid="pr-preview"]')) {
            seen.strip = performance.now();
            Reflect.set(window, "__scripts", performance.getEntriesByType("resource").map((e) => new URL(e.name).pathname).filter((p) => p.endsWith(".js")));
          }
          if (within === "" && seen.strip !== undefined && seen.firstRow === undefined) document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "3", bubbles: true }));
          if (seen.firstRow === undefined && firstRow(within)) seen.firstRow = performance.now();
          if (seen.strip === undefined || seen.firstRow === undefined) requestAnimationFrame(watch);
        };
        requestAnimationFrame(watch);
        Reflect.set(window, "__seen", seen);
      }, scope);
    },
  });
  await app.page.waitForFunction(() => {
    const seen = Reflect.get(window, "__seen") as Record<string, number>;
    return seen.strip !== undefined && seen.firstRow !== undefined;
  }, null, { timeout: 60_000 });
  const seen = await app.page.evaluate(() => Reflect.get(window, "__seen") as { strip: number; firstRow: number });
  const scripts = await app.page.evaluate(() => Reflect.get(window, "__scripts") as string[]);
  await app.page.close();
  const bodies = scripts.map((p) => readFileSync(join(server.dist, p)));
  const gzip = bodies.reduce((n, body) => n + Bun.gzipSync(body).length, 0);
  const raw = bodies.reduce((n, body) => n + body.length, 0);
  const joined = Bun.gzipSync(Buffer.concat(bodies)).length;
  return { ...seen, js: { files: scripts.length, gzip, joined, raw } };
}

async function tabSwitches(browser: Browser, server: DistServer, switches: number): Promise<number[]> {
  const app = await openApp(browser, server, "/", { init: (p) => p.addInitScript(installFirstRow) });
  const page = app.page;
  const toDiff = async (shows: string) => {
    await page.waitForTimeout(300);
    await page.keyboard.press("3");
    await page.waitForFunction((area) => (Reflect.get(window, "__firstRow") as FirstRow)("")?.textContent?.includes(area) ?? false, shows, { timeout: 60_000 });
  };
  await page.locator('[data-testid="tab-strip"]').waitFor({ timeout: 60_000 });
  await toDiff("ledger");
  await page.locator('[data-testid="tab-strip"] .wtab').nth(1).click();
  await toDiff("invoices");
  await page.locator('[data-testid="tab-strip"] .wtab').nth(0).click();
  await page.waitForFunction(() => (Reflect.get(window, "__firstRow") as FirstRow)("")?.textContent?.includes("ledger") ?? false, null, { timeout: 60_000 });
  const out: number[] = [];
  for (let i = 0; i < switches + 2; i++) {
    const area = i % 2 === 0 ? "invoices" : "ledger";
    const ms = await page.evaluate(async ({ idx, shows }) => {
      const tabs = document.querySelectorAll('[data-testid="tab-strip"] .wtab');
      const firstRow = Reflect.get(window, "__firstRow") as FirstRow;
      const start = performance.now();
      (tabs[idx] as HTMLElement).click();
      return new Promise<number>((done) => {
        const watch = () => {
          if (firstRow("")?.textContent?.includes(shows)) done(performance.now() - start);
          else requestAnimationFrame(watch);
        };
        requestAnimationFrame(watch);
      });
    }, { idx: i % 2 === 0 ? 1 : 0, shows: area });
    if (i >= 2) out.push(ms);
    await page.waitForTimeout(150);
  }
  await page.close();
  return out;
}

export function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

export function p95(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * 0.95) - 1)];
}

const round = (n: number) => Math.round(n * 10) / 10;

if (import.meta.main) {
  const dist = resolve(process.argv[2] ?? "dist");
  const runs = Number(process.argv[3] ?? 10);
  const tour = process.argv.includes("--tour");
  const server = serveDist(dist);
  const browser = await chromium.launch({ headless: true });
  try {
    const cold: ColdStart[] = [];
    for (let i = 0; i < runs; i++) cold.push(await coldStart(browser, server, "/", ""));
    const tours: ColdStart[] = [];
    if (tour) for (let i = 0; i < runs; i++) tours.push(await coldStart(browser, server, "/spike/pr/1/tour", '[data-list="tour"]'));
    const switches = await tabSwitches(browser, server, 20);
    console.info(JSON.stringify({
      dist,
      runs,
      strip_ms: cold.map((c) => round(c.strip)),
      strip_median: round(median(cold.map((c) => c.strip))),
      first_diff_row_median: round(median(cold.map((c) => c.firstRow))),
      first_tour_row_median: tour ? round(median(tours.map((c) => c.firstRow))) : null,
      initial_js: cold[0].js,
      initial_js_stable: cold.every((c) => c.js.gzip === cold[0].js.gzip),
      tab_switch_ms: switches.map(round),
      tab_switch_p95: round(p95(switches)),
    }));
  } finally {
    await browser.close();
    await server.stop();
  }
}

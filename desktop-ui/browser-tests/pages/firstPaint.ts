import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, resolve } from "node:path";
import { chromium } from "playwright";
import { installFakeBackend } from "./fakeBackend";

const TYPES: Record<string, string> = {
  ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".png": "image/png",
  ".woff2": "font/woff2", ".woff": "font/woff", ".json": "application/json", ".svg": "image/svg+xml",
};

export function serveDist(dist: string) {
  const index = join(dist, "index.html");
  return Bun.serve({
    port: 0,
    fetch(request) {
      const path = join(dist, decodeURIComponent(new URL(request.url).pathname));
      const file = existsSync(path) && statSync(path).isFile() ? path : index;
      return new Response(readFileSync(file), { headers: { "content-type": TYPES[extname(file)] ?? "application/octet-stream" } });
    },
  });
}

export interface FirstPaint {
  fcp: number;
  shell: number;
}

export async function measureFirstPaint(dist: string, runs: number, path = "/"): Promise<FirstPaint[]> {
  const server = serveDist(dist);
  const browser = await chromium.launch({ headless: true });
  const out: FirstPaint[] = [];
  try {
    for (let i = 0; i < runs; i++) {
      const page = await browser.newPage({ viewport: { width: 1200, height: 700 } });
      await page.addInitScript(installFakeBackend, { files: 12, lines: 40 });
      await page.addInitScript(() => {
        const seen = () => {
          if (document.querySelector('[data-testid="top-bar"]')) Reflect.set(window, "__shellAt", performance.now());
          else requestAnimationFrame(seen);
        };
        requestAnimationFrame(seen);
      });
      await page.goto(`http://localhost:${server.port}${path}`);
      await page.waitForFunction(
        () => Reflect.get(window, "__shellAt") !== undefined && performance.getEntriesByName("first-contentful-paint").length > 0,
        null,
        { timeout: 30_000 },
      );
      out.push(await page.evaluate(() => ({
        fcp: performance.getEntriesByName("first-contentful-paint")[0]?.startTime ?? Number.NaN,
        shell: Reflect.get(window, "__shellAt") as number,
      })));
      await page.close();
    }
  } finally {
    await browser.close();
    await server.stop(true);
  }
  return out;
}

export function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

if (import.meta.main) {
  const dist = resolve(process.argv[2] ?? "dist");
  const runs = Number(process.argv[3] ?? 15);
  const seen = await measureFirstPaint(dist, runs);
  console.info(JSON.stringify({
    dist, runs,
    fcp: median(seen.map((s) => s.fcp)),
    shell: median(seen.map((s) => s.shell)),
  }));
}

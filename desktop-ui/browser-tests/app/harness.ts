import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, resolve } from "node:path";
import type { Browser, Page } from "playwright";
import { installFakeBackend, LEDGER, type FakeBackend, type FakeScenario } from "./fakeBackend";

const TYPES: Record<string, string> = {
  ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".png": "image/png",
  ".woff2": "font/woff2", ".woff": "font/woff", ".json": "application/json", ".svg": "image/svg+xml",
};

const uiRoot = resolve(new URL("../..", import.meta.url).pathname);

export interface DistServer {
  dist: string;
  url(path: string): string;
  stop(): Promise<void>;
}

export function serveDist(dist: string): DistServer {
  const index = join(dist, "index.html");
  const server = Bun.serve({
    port: 0,
    fetch(request) {
      const path = join(dist, decodeURIComponent(new URL(request.url).pathname));
      const file = path.startsWith(dist) && existsSync(path) && statSync(path).isFile() ? path : index;
      return new Response(readFileSync(file), { headers: { "content-type": TYPES[extname(file)] ?? "application/octet-stream" } });
    },
  });
  return {
    dist,
    url: (path) => `http://localhost:${server.port}${path}`,
    stop: () => server.stop(true),
  };
}

export function builtDist(): string {
  const given = process.env.ER_APP_DIST;
  if (given) return resolve(given);
  const built = Bun.spawnSync(["bun", "run", "build"], { cwd: uiRoot, stdout: "pipe", stderr: "pipe" });
  if (built.exitCode !== 0) throw new Error(`bun run build failed:\n${built.stderr.toString()}`);
  return join(uiRoot, "dist");
}

let tourModeSends = 0;

export function tourModeSendCount(): number {
  return tourModeSends;
}

export interface AppPage {
  page: Page;
  errors: string[];
  backend(): Promise<FakeBackend>;
}

export async function openApp(
  browser: Browser,
  server: DistServer,
  path: string,
  options: { scenario?: FakeScenario; init?: (page: Page) => Promise<void> } = {},
): Promise<AppPage> {
  const errors: string[] = [];
  const page = await browser.newPage({ viewport: { width: 1200, height: 700 } });
  page.on("pageerror", (e) => errors.push(process.env.ER_STACK ? String(e.stack) : e.message));
  page.on("console", (message) => {
    if (message.type() !== "error") return;
    const text = message.text();
    errors.push(`console.error: ${process.env.ER_STACK ? text : text.split("\n")[0]}`);
  });
  await page.exposeFunction("__fakeTourModeSent", () => {
    tourModeSends += 1;
    errors.push('set_diff_mode {mode: "tour"} was sent');
  });
  await page.addInitScript(installFakeBackend, options.scenario ?? LEDGER);
  await options.init?.(page);
  await page.goto(server.url(path));
  return {
    page,
    errors,
    backend: () => page.evaluate(() => Reflect.get(window, "__fakeBackend") as FakeBackend),
  };
}

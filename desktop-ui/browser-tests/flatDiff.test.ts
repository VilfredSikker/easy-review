import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";
import type { Harness, Scenario, ScenarioFile } from "./flatDiff/scenario";

const root = new URL("..", import.meta.url).pathname;

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await createServer({
    root,
    configFile: `${root}vite.config.ts`,
    cacheDir: join(tmpdir(), "er-flat-diff-vite"),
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

async function open(scenario: Scenario) {
  page = await browser.newPage({ viewport: { width: 1000, height: 600 } });
  await page.addInitScript((value) => Object.assign(window, { scenario: value }), scenario);
  const { port } = server.httpServer!.address() as { port: number };
  await page.goto(`http://localhost:${port}/browser-tests/flatDiff/index.html`);
  await page.waitForFunction(() => "harness" in window, null, { timeout: 30_000 });
}

const harness = () => page.evaluateHandle(() => Reflect.get(window, "harness") as Harness);

async function drive<R>(run: (h: Harness) => R): Promise<Awaited<R>> {
  return (await (await harness()).evaluate(run as (h: unknown) => R)) as Awaited<R>;
}

async function setFiles(files: ScenarioFile[], hold = false): Promise<void> {
  await (await harness()).evaluate((h, [next, held]) => {
    if (held) h.hold();
    h.setFiles(1, next);
  }, [files, hold] as const);
}

function file(name: string, lines: string[] = Array.from({ length: 60 }, (_, i) => `line ${i}`)): ScenarioFile {
  return { path: `src/${name}.js`, hash: `hash-${name}`, lines };
}

const numbered = (count: number, prefix = "f") =>
  Array.from({ length: count }, (_, i) => file(`${prefix}${String(i).padStart(2, "0")}`));

const bar = () => page.locator("[data-diff-search-bar]");
const shown = (text: string) => page.getByText(text, { exact: false }).first().waitFor({ timeout: 5_000 });

describe("searching a diff whose files are not loaded yet", () => {
  const withNeedle = () => [...numbered(40), file("zz", ["const needle = 1;"])];

  it("finds a match in a file never scrolled to", async () => {
    await open({ tabs: { 1: withNeedle() } });
    await shown("line 0");
    await drive((h) => h.search("needle"));
    await bar().getByText("1 / 1").waitFor({ timeout: 10_000 });
    expect(await bar().innerText()).not.toContain("not searched");
    const requests = await drive((h) => h.requests);
    expect(Math.max(...requests.map((hashes) => hashes.length))).toBeLessThanOrEqual(12);
    expect(new Set(requests.flat()).size).toBe(requests.flat().length);
  }, 40_000);

  it("leaves the page responsive while it loads a large diff", async () => {
    const files = Array.from({ length: 200 }, (_, i) => file(`p${i}`, Array.from({ length: 300 }, (_line, j) => `const v${j} = ${i};`)));
    await open({ tabs: { 1: files } });
    await shown("const v0");
    await page.evaluate(() => {
      const gaps: number[] = [];
      let last = performance.now();
      setInterval(() => {
        gaps.push(performance.now() - last);
        last = performance.now();
      }, 5);
      Object.assign(window, { gaps });
    });
    await drive((h) => h.search("nothing here"));
    await page.waitForFunction(() => (Reflect.get(window, "harness") as Harness).requests.length > 14, null, { timeout: 20_000 });
    await bar().getByText("searching").waitFor({ state: "detached", timeout: 20_000 });
    const worst = await page.evaluate(() => Math.max(...(Reflect.get(window, "gaps") as number[])));
    expect(worst).toBeLessThan(400);
  }, 60_000);

  it("lists a usage in a file never scrolled to", async () => {
    await open({ tabs: { 1: withNeedle() } });
    await shown("line 0");
    await drive((h) => h.usages("needle"));
    await page.locator("[data-usage-idx]").first().waitFor({ timeout: 10_000 });
    expect(await page.locator("[data-usage-idx]").count()).toBe(1);
  }, 40_000);

  it("says how many files are still being searched", async () => {
    await open({ tabs: { 1: withNeedle() } });
    await shown("line 0");
    await drive((h) => {
      h.hold();
      h.search("needle");
    });
    await bar().getByText(/searching \d+ files/).waitFor({ timeout: 5_000 });
    await drive((h) => h.release());
    await bar().getByText("1 / 1").waitFor({ timeout: 10_000 });
    expect(await bar().innerText()).not.toContain("searching");
  }, 40_000);

  it("reports files it could not load and asks for each once", async () => {
    await open({ tabs: { 1: withNeedle() }, refused: ["hash-zz"] });
    await shown("line 0");
    await drive((h) => h.search("needle"));
    await bar().getByText(/not searched/).waitFor({ timeout: 10_000 });
    await page.waitForTimeout(500);
    const asked = (await drive((h) => h.requests)).flat().filter((hash) => hash === "hash-zz");
    expect(asked.length).toBe(1);
  }, 40_000);

  it("keeps the line on screen while files above it load", async () => {
    const files = withNeedle();
    await open({ tabs: { 1: files } });
    await shown("line 0");
    const top = () => page.evaluate(() => {
      const view = document.querySelector(".vscroll")!;
      const edge = view.getBoundingClientRect().top + 60;
      const rows = [...view.querySelectorAll("[data-row-idx]")];
      const row = rows.find((el) => el.getBoundingClientRect().bottom > edge)!;
      return [row.getAttribute("data-row-identity"), Math.round(row.getBoundingClientRect().top)];
    });
    await page.evaluate(() => (document.querySelector(".vscroll")!.scrollTop = 30_000));
    await page.waitForTimeout(500);
    const before = await top();
    await drive((h) => h.search("needle"));
    await bar().getByText("1 / 1").waitFor({ timeout: 10_000 });
    await page.waitForTimeout(300);
    expect(await top()).toEqual(before);
  }, 40_000);
});

describe("loading files while the view moves", () => {
  it("requests the new tab's files while the old tab's are still out", async () => {
    await open({ tabs: { 1: numbered(8, "a"), 2: numbered(8, "b") } });
    await shown("line 0");
    await setFiles(numbered(8, "c"), true);
    await page.waitForTimeout(300);
    await drive((h) => h.activate(2));
    await drive((h) => h.release());
    await shown("line 0");
    const asked = (await drive((h) => h.requests)).flat();
    expect(asked).toContain("hash-b00");
  }, 40_000);

  it("requests a file's new hunks when it changes during a load", async () => {
    await open({ tabs: { 1: [file("a")] } });
    await shown("line 0");
    await setFiles([{ ...file("a"), hash: "second", lines: ["second version"] }], true);
    await page.waitForTimeout(300);
    await setFiles([{ ...file("a"), hash: "third", lines: ["third version"] }]);
    await page.waitForTimeout(300);
    await drive((h) => h.release());
    await shown("third version");
  }, 40_000);
});

describe("a very long line", () => {
  const long = "var a=1;".repeat(37_500);
  const row = () => page.locator('[data-row-identity="cu:src/app.js:0:1"]');

  it("is drawn as a bounded prefix with a way to show the rest", async () => {
    await open({ tabs: { 1: [file("app", ["const short = 1;", long])] } });
    await page.waitForFunction(
      () => document.querySelector('[data-row-identity="cu:src/app.js:0:0"] span[style*="color"]') !== null,
      null,
      { timeout: 30_000 },
    );
    expect(await row().locator("*").count()).toBeLessThan(30);
    expect((await row().textContent())!.length).toBeLessThan(6_000);
    await row().getByRole("button", { name: /show full line/i }).click();
    expect((await row().textContent())!.length).toBeGreaterThanOrEqual(long.length);
    expect(await row().locator("*").count()).toBeLessThan(30);
  }, 60_000);
});

describe("a single review finishing in the background", () => {
  const start = async () => {
    await open({ tabs: { 1: [file("a")], 2: [file("b")] } });
    await shown("line 0");
    await drive((h) => h.startReview());
  };
  const finished = async () => {
    await drive((h) => h.finishReview());
    await page.waitForFunction(() => (Reflect.get(window, "harness") as Harness).accepted() === 1, null, { timeout: 5_000 });
    await page.waitForTimeout(100);
    return drive((h) => h.reviewerFilter());
  };

  it("leaves another tab's reviewer filter alone", async () => {
    await start();
    const before = await drive((h) => h.reviewerFilter());
    await drive((h) => h.activate(2));
    expect(await finished()).toBe(before);
  }, 40_000);

  it("shows its findings on the tab that started it", async () => {
    await start();
    const before = await drive((h) => h.reviewerFilter());
    expect(await finished()).not.toBe(before);
  }, 40_000);
});

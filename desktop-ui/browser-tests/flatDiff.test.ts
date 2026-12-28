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
    configFile: `${root}vite.base.ts`,
    cacheDir: join(tmpdir(), "er-flat-diff-vite"),
    logLevel: "silent",
    server: { port: 0, strictPort: false, hmr: false },
    optimizeDeps: { entries: ["browser-tests/flatDiff/index.html", "src/lib/highlightWorker.ts"] },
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

  it("gives the page a turn between batches of a large diff, with no long stall", async () => {
    const files = Array.from({ length: 200 }, (_, i) => file(`p${i}`, Array.from({ length: 300 }, (_line, j) => `const v${j} = ${i};`)));
    await open({ tabs: { 1: files } });
    await shown("const v0");
    await page.evaluate(() => {
      let last = performance.now();
      let worst = 0;
      const turn = () => {
        const now = performance.now();
        worst = Math.max(worst, now - last);
        last = now;
        return worst;
      };
      setInterval(turn, 5);
      Object.assign(window, { worstStall: turn });
    });
    await drive((h) => h.search("nothing here"));
    await bar().getByText(/searching/).waitFor({ timeout: 5_000 });
    await bar().getByText(/searching/).waitFor({ state: "detached", timeout: 20_000 });
    const stall = await page.evaluate(() => (Reflect.get(window, "worstStall") as () => number)());
    expect(stall).toBeLessThan(1_000);
    const tasks = await drive((h) => h.requestTasks);
    expect(tasks.length).toBeGreaterThan(14);
    expect(new Set(tasks).size).toBeGreaterThan(tasks.length / 2);
  }, 60_000);

  it("lists a usage in a file never scrolled to", async () => {
    await open({ tabs: { 1: withNeedle() } });
    await shown("line 0");
    await drive((h) => h.usages("needle"));
    await page.locator("[data-usage-idx]").first().waitFor({ timeout: 10_000 });
    expect(await page.locator("[data-usage-idx]").count()).toBe(1);
  }, 40_000);

  it("labels a usage list that hit the match cap with the cap", async () => {
    const crowded = file("crowded", Array.from({ length: 2600 }, (_, i) => `needle(${i}, needle);`));
    await open({ tabs: { 1: [file("aa"), crowded] } });
    await shown("line 0");
    await drive((h) => h.usages("needle"));
    await page.getByText("5000+ usages").waitFor({ timeout: 20_000 });
  }, 60_000);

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

describe("changing the query", () => {
  it("counts from the first match of the new query when Enter comes before the debounce", async () => {
    const lines = Array.from({ length: 60 }, (_, i) => `line ${i}`);
    lines[10] = "handle();";
    lines[50] = "handleSave();";
    await open({ tabs: { 1: [file("app", lines)] } });
    await shown("line 0");
    await drive((h) => h.search("handleSave"));
    await bar().getByText("1 / 1").waitFor({ timeout: 10_000 });
    await bar().getByRole("textbox").press("Enter");
    await bar().getByRole("textbox").fill("handle");
    await bar().getByRole("textbox").press("Enter");
    await page.waitForTimeout(400);
    expect(await bar().innerText()).toContain("1 / 2");
    await bar().getByRole("textbox").press("Enter");
    await page.waitForTimeout(200);
    expect(await bar().innerText()).toContain("2 / 2");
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

describe("a list that is not shown", () => {
  const held = () => page.evaluate(() => document.querySelector('[data-list="diff"]')?.getAttribute("data-keys-held"));

  it("holds no keys, keeps its last rows painted and reads nothing until it is shown", async () => {
    await open({ tabs: { 1: [file("a")] } });
    await shown("line 0");
    await page.waitForFunction(() => document.querySelector('[data-list="diff"]')?.getAttribute("data-keys-held") === "1");
    await drive((h) => h.show(false));
    await page.waitForFunction(() => document.querySelector('[data-list="diff"]')?.getAttribute("data-keys-held") === "0");
    const before = (await drive((h) => h.requests)).length;
    await setFiles([{ ...file("a"), hash: "second", lines: ["second version"] }]);
    await page.waitForTimeout(400);
    expect(await page.getByText("line 0").count()).toBeGreaterThan(0);
    expect(await page.getByText("second version").count()).toBe(0);
    expect((await drive((h) => h.requests)).slice(before).flat()).not.toContain("second");
    expect(await held()).toBe("0");
    await drive((h) => h.show(true));
    await shown("second version");
    expect(await held()).toBe("1");
  }, 40_000);
});

describe("a long diff", () => {
  const rows = () => page.evaluate(() => document.querySelectorAll(".vscroll [data-row-identity]").length);
  const firstFileRow = () => page.locator('[data-row-identity^="cu:src/f00.js:"]');
  const lastRow = () =>
    page.evaluate(
      () => [...document.querySelectorAll(".vscroll [data-row-identity]")].at(-1)?.getAttribute("data-row-identity") ?? null,
    );
  const toBottom = async () => {
    const before = await lastRow();
    await page.evaluate(() => {
      const view = document.querySelector(".vscroll")!;
      view.scrollTop = view.scrollHeight;
    });
    await page.waitForFunction(
      (prev) => [...document.querySelectorAll(".vscroll [data-row-identity]")].at(-1)?.getAttribute("data-row-identity") !== prev,
      before,
      { timeout: 5_000 },
    );
  };

  it("scrolls through every file in one list and draws only the rows near the viewport", async () => {
    await open({ tabs: { 1: [...numbered(40), file("zz", ["the last file"])] } });
    await shown("line 0");
    expect(await firstFileRow().count()).toBeGreaterThan(0);
    expect(await rows()).toBeLessThan(400);
    for (let i = 0; i < 20 && (await page.getByText("the last file").count()) === 0; i++) {
      await toBottom();
    }
    await shown("the last file");
    expect(await rows()).toBeLessThan(400);
    expect(await firstFileRow().count()).toBe(0);
  }, 60_000);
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

describe("a very long line shown in full", () => {
  const long = "var a=1;".repeat(37_500);
  const row = () => page.locator('[data-row-identity="cu:src/app.js:0:1"]');
  const scrolled = () => page.evaluate(() => {
    const view = document.querySelector(".vscroll")!;
    return { top: Math.round(view.scrollTop), height: view.scrollHeight };
  });

  it("keeps its text and its height when it scrolls out of view and back", async () => {
    const lines = ["const short = 1;", long, ...Array.from({ length: 200 }, (_, i) => `line ${i}`)];
    await open({ tabs: { 1: [file("app", lines)] } });
    await row().getByRole("button", { name: /show full line/i }).click();
    await page.waitForTimeout(500);
    const { height } = await scrolled();
    expect(height).toBeGreaterThan(50_000);
    await page.evaluate(() => (document.querySelector(".vscroll")!.scrollTop = 1e9));
    await page.waitForTimeout(500);
    expect(await row().count()).toBe(0);
    await page.evaluate((top) => (document.querySelector(".vscroll")!.scrollTop = top), height - 7_000);
    await page.waitForTimeout(800);
    expect(await scrolled()).toEqual({ top: height - 7_000, height });
    expect((await row().textContent())!.length).toBeGreaterThanOrEqual(long.length);
  }, 60_000);

  const rest = Array.from({ length: 200 }, (_, i) => `line ${i}`);
  const wide = "变量".repeat(30_000);
  const shrinks = async (change: () => Promise<void>, before: number) => {
    await row().getByRole("button", { name: /show full line/i }).click();
    await page.evaluate(() => (document.querySelector(".vscroll")!.scrollTop = 30_000));
    await page.waitForTimeout(500);
    expect((await scrolled()).height).toBeGreaterThan(before + 6_000);
    await page.evaluate(() => (document.querySelector(".vscroll")!.scrollTop = 1_000));
    await page.waitForTimeout(500);
    expect((await scrolled()).height).toBeGreaterThan(before + 10_000);
    await page.evaluate(() => (document.querySelector(".vscroll")!.scrollTop = 1e9));
    await page.waitForTimeout(500);
    expect(await row().count()).toBe(0);
    await change();
    await page.waitForTimeout(800);
    expect(Math.abs((await scrolled()).height - before)).toBeLessThan(5_000);
  };

  it("leaves no tall gap in another tab with the same line", async () => {
    const lines = ["const short = 1;", wide, ...rest];
    await open({ tabs: { 1: [file("app", lines)], 2: [file("app", lines)] } });
    await drive((h) => h.activate(2));
    await page.waitForTimeout(800);
    const { height } = await scrolled();
    await drive((h) => h.activate(1));
    await page.waitForTimeout(500);
    await page.evaluate(() => (document.querySelector(".vscroll")!.scrollTop = 0));
    await shrinks(() => drive((h) => h.activate(2)), height);
  }, 60_000);

  it("leaves no tall gap when the line's text changes out of view", async () => {
    await open({ tabs: { 1: [file("app", ["const short = 1;", wide, ...rest])] } });
    await row().waitFor();
    await page.waitForTimeout(500);
    const { height } = await scrolled();
    const other = { ...file("app", ["const short = 1;", "数字".repeat(30_000), ...rest]), hash: "hash-next" };
    await shrinks(() => setFiles([other]), height);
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

import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, tourModeSendCount, type AppPage, type DistServer } from "./app/harness";
import type { FakeScenario } from "./app/fakeBackend";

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

const SCENARIO: FakeScenario = { files: 30, lines: 50, tabs: 2 };
const FILE = "src/ledger/entry020.js";
const FILE_ROW = 20 * 52;

async function open(path: string) {
  app = await openApp(browser, server, path, { scenario: SCENARIO });
  page = app.page;
}

const settle = async () => {
  await page.waitForTimeout(500);
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
};

const location_ = () => new URL(page.url());
const historyLength = () => page.evaluate(() => history.length);
const rows = (list: "diff" | "tour") => page.locator(`[data-list="${list}"] [data-row-idx]`).first().waitFor();
const scrollTop = (list: "diff" | "tour") =>
  page.evaluate((name) => Math.round(document.querySelector(`[data-list="${name}"] .vscroll`)!.scrollTop), list);
const treeRow = (path: string) => page.locator(`[data-testid="review-layer-diff"] [title="${path}"]`).first();

async function headerOffset(selector: string, text: string): Promise<number | null> {
  return page.evaluate(
    ([css, wanted]) => {
      const list = document.querySelector(css.split(" ")[0])!;
      const view = list.querySelector(".vscroll")!;
      const head = [...document.querySelectorAll(css)].find((el) => el.textContent?.includes(wanted));
      return head ? Math.round(head.getBoundingClientRect().top - view.getBoundingClientRect().top) : null;
    },
    [selector, text],
  );
}

const topRow = (list: "diff" | "tour") =>
  page.evaluate((name) => {
    const view = document.querySelector(`[data-list="${name}"] .vscroll`)!;
    const line = view.getBoundingClientRect().top + 41;
    const drawn = [...view.querySelectorAll("[data-row-idx]")].filter((el) => el.getBoundingClientRect().bottom > line);
    return Math.min(...drawn.map((el) => Number(el.getAttribute("data-row-idx"))));
  }, list);

async function scrollBy(list: "diff" | "tour", delta: number): Promise<number> {
  await page.evaluate(([name, by]) => void (document.querySelector(`[data-list="${name}"] .vscroll`)!.scrollTop += by as number), [list, delta] as const);
  await settle();
  return scrollTop(list);
}

describe("?file= on the Diff", () => {
  it("writes the tree click into the URL without a Back step", async () => {
    await open("/pr/1/overview");
    await page.locator('[data-testid="overview-view"]').waitFor();
    await page.keyboard.press("3");
    await rows("diff");
    const entered = await historyLength();
    await treeRow(FILE).click();
    await page.waitForFunction((file) => new URL(location.href).searchParams.get("file") === file, FILE);
    await treeRow("src/ledger/entry005.js").click();
    await page.waitForFunction(() => location.search.includes("entry005"));
    expect(await historyLength()).toBe(entered);
    await page.goBack();
    await page.waitForFunction(() => location.pathname === "/pr/1/overview");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("lands a reload on the file, and lets the reader scroll away", async () => {
    await open("/pr/1/diff");
    await rows("diff");
    await treeRow(FILE).click();
    await page.waitForFunction(() => location.search.includes("entry020"));
    await settle();
    await page.reload();
    await rows("diff");
    await settle();
    expect(location_().searchParams.get("file")).toBe(FILE);
    const top = await topRow("diff");
    expect(top).toBeGreaterThanOrEqual(FILE_ROW - 2);
    expect(top).toBeLessThanOrEqual(FILE_ROW + 4);
    const away = await scrollBy("diff", -600);
    await settle();
    expect(Math.abs((await scrollTop("diff")) - away)).toBeLessThanOrEqual(60);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("does not jump again when Back returns to a URL the list already acted on", async () => {
    await open("/pr/1/diff");
    await rows("diff");
    await treeRow(FILE).click();
    await page.waitForFunction(() => location.search.includes("entry020"));
    await settle();
    const away = await scrollBy("diff", -600);
    await page.keyboard.press("1");
    await page.locator('[data-testid="overview-view"]').waitFor();
    await page.goBack();
    await rows("diff");
    await settle();
    expect(location_().searchParams.get("file")).toBe(FILE);
    expect(Math.abs((await scrollTop("diff")) - away)).toBeLessThanOrEqual(60);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("lands a reload on a file of a tab the service has not made active yet", async () => {
    await open("/pr/2/diff?file=src%2Finvoices%2Fentry020.js");
    await rows("diff");
    await page.locator('[data-list="diff"] [data-row-idx]', { hasText: "invoices" }).first().waitFor();
    await settle();
    const top = await topRow("diff");
    const identity = await page.locator(`[data-list="diff"] [data-row-idx="${top}"]`).first().getAttribute("data-row-identity");
    expect(identity).toContain("src/invoices/entry020.js");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens the diff at the top for a file it does not have", async () => {
    await open("/pr/1/diff?file=src%2Fledger%2Fgone.js");
    await rows("diff");
    await settle();
    expect(await scrollTop("diff")).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

describe("?pillar= on the Tour", () => {
  const pillarButton = () => page.locator('[data-list="tour"] .tour-rail button.ph', { hasText: "Balances" });
  const headerTop = () => headerOffset('[data-list="tour"] .pillar-row', "Balances");

  it("writes a rail click into the URL without a Back step, and a reload lands on the pillar", async () => {
    await open("/pr/1/overview");
    await page.locator('[data-testid="overview-view"]').waitFor();
    await page.keyboard.press("2");
    await rows("tour");
    const entered = await historyLength();
    await pillarButton().click();
    await page.waitForFunction(() => new URL(location.href).searchParams.get("pillar") === "p-balance");
    expect(await historyLength()).toBe(entered);
    await settle();
    await page.reload();
    await rows("tour");
    await settle();
    expect(location_().searchParams.get("pillar")).toBe("p-balance");
    const offset = await headerTop();
    expect(offset).not.toBeNull();
    expect(Math.abs(offset!)).toBeLessThanOrEqual(60);
    await page.goBack();
    await page.waitForFunction(() => location.pathname === "/pr/1/overview");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("follows an Overview link to a pillar the rail already named", async () => {
    await open("/pr/1/tour");
    await rows("tour");
    await pillarButton().click();
    await page.waitForFunction(() => location.search.includes("p-balance"));
    await settle();
    await scrollBy("tour", -600);
    await page.keyboard.press("1");
    await page.locator('[data-testid="overview-view"]').waitFor();
    await page.locator('[data-testid="overview-tour-row"]').nth(1).click();
    await rows("tour");
    await settle();
    expect(Math.abs((await headerTop())!)).toBeLessThanOrEqual(60);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps the reader's scroll when Back returns past the Overview to a pillar it already landed on", async () => {
    await open("/pr/1/tour?pillar=p-balance");
    await rows("tour");
    await settle();
    expect(Math.abs((await headerTop())!)).toBeLessThanOrEqual(60);
    const away = await scrollBy("tour", -600);
    await page.keyboard.press("1");
    await page.locator('[data-testid="overview-view"]').waitFor();
    await page.goBack();
    await page.waitForFunction(() => location.pathname === "/pr/1/tour");
    await rows("tour");
    await settle();
    expect(location_().searchParams.get("pillar")).toBe("p-balance");
    expect(Math.abs((await scrollTop("tour")) - away)).toBeLessThanOrEqual(60);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("forgets a pillar the tour does not name, so a later diff that has it does not jump", async () => {
    await open("/pr/1/tour?pillar=p-late");
    await rows("tour");
    await settle();
    expect(await scrollTop("tour")).toBe(0);
    await page.keyboard.press("Control+2");
    await page.waitForFunction(() => location.pathname.startsWith("/pr/2/"));
    await page.evaluate(() => (Reflect.get(window, "__fakeServiceAddPillar") as (tab: number, id: string) => void)(1, "p-late"));
    await page.keyboard.press("Control+1");
    await page.waitForFunction(() => location.pathname === "/pr/1/tour");
    await rows("tour");
    await page.locator('[data-list="tour"] .tour-rail button.ph', { hasText: "Payout runs" }).waitFor();
    await settle();
    expect(await scrollTop("tour")).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

describe("filters", () => {
  const panelButton = (name: RegExp) => page.getByRole("button", { name }).first();
  const pressed = (name: RegExp) => panelButton(name).getAttribute("aria-pressed");

  it("keeps the kind preference over a reload, and the session choice over a tab switch, out of the URL", async () => {
    await open("/pr/1/diff");
    await rows("diff");
    await page.getByRole("tab", { name: /Comments/ }).first().click();
    await panelButton(/^Questions \d/).click();
    await panelButton(/^open \d/i).click();
    expect(location_().search).toBe("");
    await page.keyboard.press("Control+2");
    await page.waitForFunction(() => location.pathname.startsWith("/pr/2/"));
    await page.keyboard.press("3");
    await rows("diff");
    await page.getByRole("tab", { name: /Comments/ }).first().click();
    expect(await pressed(/^Questions \d/)).toBe("true");
    expect(await pressed(/^open \d/i)).toBe("true");
    expect(location_().search).toBe("");
    await page.reload();
    await rows("diff");
    await page.getByRole("tab", { name: /Comments/ }).first().click();
    expect(await pressed(/^Questions \d/)).toBe("true");
    expect(await pressed(/^open \d/i)).toBe("false");
    expect(app.errors).toEqual([]);
  }, 60_000);
});

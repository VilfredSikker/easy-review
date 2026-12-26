import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, tourModeSendCount, type AppPage, type DistServer } from "./app/harness";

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

async function start() {
  app = await openApp(browser, server, "/", { scenario: { files: 12, lines: 2, tabs: 2 } });
  page = app.page;
  await page.setViewportSize({ width: 1200, height: 420 });
  await onOverview(1);
}

const overview = () => page.locator('[data-testid="overview-view"]');

async function onOverview(tab: number) {
  await page.waitForURL(server.url(`/pr/${tab}/overview`));
  await overview().waitFor();
  await page.locator('[data-testid="view-tab-overview"][aria-selected="true"]').waitFor();
}

async function onDiff(tab: number) {
  await page.waitForURL(server.url(`/pr/${tab}/diff`));
  await page.locator('[data-testid="view-tab-diff"][aria-selected="true"]').waitFor();
}

async function scrollOverview(top: number) {
  const room = await overview().evaluate((el) => el.scrollHeight - el.clientHeight);
  expect(room).toBeGreaterThan(top);
  await overview().evaluate((el, to) => {
    el.scrollTop = to;
    el.dispatchEvent(new Event("scroll"));
  }, top);
}

async function overviewAt(top: number) {
  await page.waitForFunction(
    (to) => document.querySelector('[data-testid="overview-view"]')?.scrollTop === to,
    top,
    { timeout: 5_000 },
  );
}

const call = (name: string, ...args: unknown[]) =>
  page.evaluate(
    ([fn, rest]) => (Reflect.get(window, fn as string) as (...a: unknown[]) => void)(...(rest as unknown[])),
    [name, args] as const,
  );

describe("the Overview page", () => {
  it("restores the scroll of each history entry on Back and Forward", async () => {
    await start();
    await scrollOverview(160);
    await page.locator(".wtab").nth(1).click();
    await onOverview(2);
    await scrollOverview(90);
    await page.locator(".wtab").nth(0).click();
    await onOverview(1);
    await overviewAt(160);
    await scrollOverview(40);
    await page.goBack();
    await onOverview(2);
    await overviewAt(90);
    await page.goBack();
    await onOverview(1);
    await overviewAt(160);
    await page.goForward();
    await onOverview(2);
    await page.goForward();
    await onOverview(1);
    await overviewAt(40);
    await page.getByRole("button", { name: /^(Easy Review )?Settings$/ }).first().click();
    await page.waitForURL(server.url("/settings"));
    await page.goBack();
    await onOverview(1);
    await overviewAt(40);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("comes back to its scroll when key 1 returns to it", async () => {
    await start();
    await scrollOverview(140);
    await page.mouse.click(5, 300);
    await page.keyboard.press("3");
    await onDiff(1);
    expect(await overview().count()).toBe(0);
    await page.keyboard.press("1");
    await onOverview(1);
    await overviewAt(140);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("hands analytics and memory to the Repo Home pages", async () => {
    app = await openApp(browser, server, "/", {
      scenario: { files: 2, lines: 2, tabs: 1, prTabs: true, projects: [{ id: "ledger", remote: "northwind/ledger" }] },
    });
    page = app.page;
    await onOverview(1);
    const analytics = page.getByTestId("overview-repo-analytics");
    expect(await analytics.getAttribute("href")).toBe("/repo/ledger/analytics");
    await page.getByTestId("overview-repo-memory").click();
    await page.waitForURL(server.url("/repo/ledger/memory"));
    await page.getByTestId("repo-home").waitFor();
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens a tab seen for the first time on its Overview", async () => {
    await start();
    await page.keyboard.press("3");
    await onDiff(1);
    await page.locator(".wtab").nth(1).click();
    await onOverview(2);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("returns a tab left on Diff to Diff, also after it is closed and opened again", async () => {
    await start();
    await page.keyboard.press("3");
    await onDiff(1);
    await page.locator(".wtab").nth(1).click();
    await onOverview(2);
    await page.locator(".wtab").nth(0).click();
    await onDiff(1);
    await page.getByRole("button", { name: "Close tab northwind ledger" }).click();
    await onOverview(2);
    await call("__fakeServiceOpen", 4);
    await onDiff(4);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

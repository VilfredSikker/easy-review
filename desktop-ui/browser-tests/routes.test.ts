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

const SCENARIO = { files: 40, lines: 4, tabs: 2 };

async function open(path: string) {
  app = await openApp(browser, server, path, { scenario: SCENARIO });
  page = app.page;
}

async function onDiff() {
  await open("/");
  await page.waitForURL(server.url("/pr/1/overview"));
  await page.locator('[data-testid="view-tab-overview"][aria-selected="true"]').waitFor();
  await page.keyboard.press("3");
  await page.waitForURL(server.url("/pr/1/diff"));
  await page.locator("[data-row-idx]").first().waitFor();
}

const historyLength = () => page.evaluate(() => history.length);

async function openSettings() {
  await page.getByRole("button", { name: /^(Easy Review )?Settings$/ }).first().click();
  await page.waitForURL(server.url("/settings"));
  await page.getByRole("button", { name: "‹ Back to review" }).waitFor();
}

async function sectionInView(id: string): Promise<boolean> {
  return page.evaluate((target) => {
    const section = document.getElementById(target);
    const main = document.getElementById("settings-main");
    if (!section || !main) return false;
    const top = section.getBoundingClientRect().top - main.getBoundingClientRect().top;
    return top >= -1 && top < main.clientHeight;
  }, id);
}

describe("pages and the URL", () => {
  it("lands a deep link to a Settings section on that section, also after a reload", async () => {
    await open("/settings/risk-rules");
    await page.locator('[role="tab"][aria-selected="true"]', { hasText: "Review" }).waitFor();
    await page.locator("#settings-risk-rules").waitFor();
    await page.waitForFunction(() => document.getElementById("settings-risk-rules") !== null);
    expect(await sectionInView("settings-risk-rules")).toBe(true);
    await page.reload();
    await page.locator("#settings-risk-rules").waitFor();
    expect(new URL(page.url()).pathname).toBe("/settings/risk-rules");
    expect(await page.locator('[role="tab"][aria-selected="true"]').innerText()).toContain("Review");
    expect(await sectionInView("settings-risk-rules")).toBe(true);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("returns from Settings to the page the reader came from, by Back and by its Back button", async () => {
    await onDiff();
    await openSettings();
    await page.goBack();
    await page.waitForURL(server.url("/pr/1/diff"));
    await page.locator('[data-testid="view-tab-diff"][aria-selected="true"]').waitFor();
    await openSettings();
    await page.getByRole("button", { name: "‹ Back to review" }).click();
    await page.waitForURL(server.url("/pr/1/diff"));
    await page.locator('[data-testid="view-tab-diff"][aria-selected="true"]').waitFor();
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("changes the Settings section without adding a Back step", async () => {
    await onDiff();
    await openSettings();
    const entered = await historyLength();
    await page.getByRole("tab", { name: /Review/ }).click();
    await page.waitForURL(server.url("/settings/review"));
    await page.getByRole("tab", { name: /AI/ }).click();
    await page.waitForURL(server.url("/settings/ai"));
    expect(await historyLength()).toBe(entered);
    await page.goBack();
    await page.waitForURL(server.url("/pr/1/diff"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("leaves the Inbox on Esc for the page it was opened from", async () => {
    await onDiff();
    await page.locator('button[title="Inbox"]').click();
    await page.waitForURL(server.url("/inbox"));
    await page.mouse.click(5, 300);
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/pr/1/diff"));
    await page.locator('[data-testid="view-tab-diff"][aria-selected="true"]').waitFor();
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("sends a reader with no tab and no project to the full-window welcome", async () => {
    app = await openApp(browser, server, "/", { scenario: { files: 0, lines: 0, tabs: 0 } });
    page = app.page;
    await page.waitForURL(server.url("/welcome"));
    await page.locator('[data-testid="welcome"]').waitFor();
    expect(await page.locator('[data-testid="loading"]').count()).toBe(0);
    expect(await page.locator('button[title="Inbox"]').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  const sidebarPr = () => page.getByRole("button", { name: /Post ledger entries/ }).first();

  async function onDiffWithSidebar() {
    app = await openApp(browser, server, "/", { scenario: { ...SCENARIO, sidebarPr: true } });
    page = app.page;
    await page.waitForURL(server.url("/pr/1/overview"));
    await page.getByPlaceholder(/Search/).first().fill("ledger entries");
    await sidebarPr().waitFor();
    await page.evaluate(() => (document.activeElement as HTMLElement).blur());
    await page.keyboard.press("3");
    await page.waitForURL(server.url("/pr/1/diff"));
  }

  it("opens a sidebar PR on its Overview first and its last page after, each as one history entry", async () => {
    await onDiffWithSidebar();
    let entries = await historyLength();
    await sidebarPr().click({ modifiers: ["ControlOrMeta"] });
    await page.waitForURL(server.url("/pr/3/overview"));
    expect(await historyLength()).toBe(entries + 1);
    await page.keyboard.press("3");
    await page.waitForURL(server.url("/pr/3/diff"));
    await page.keyboard.press("ControlOrMeta+1");
    await page.waitForURL(server.url("/pr/1/diff"));
    entries = await historyLength();
    await sidebarPr().click();
    await page.waitForURL(server.url("/pr/3/diff"));
    expect(await historyLength()).toBe(entries + 1);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("leaves the Inbox for the PR the sidebar opens", async () => {
    await onDiffWithSidebar();
    await page.locator('button[title="Inbox"]').click();
    await page.waitForURL(server.url("/inbox"));
    await sidebarPr().click({ modifiers: ["ControlOrMeta"] });
    await page.waitForURL(server.url("/pr/3/overview"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("hides the sidebar on Settings, and leaves Settings for the tab the reader clicks", async () => {
    await onDiffWithSidebar();
    await openSettings();
    expect(await sidebarPr().count()).toBe(0);
    await page.locator('[data-testid="tab-strip"]').getByText("northwind invoices").click();
    await page.waitForURL(server.url("/pr/2/overview"));
    expect(app.errors).toEqual([]);
  }, 60_000);


  it("opens a Settings section from a panel action, and its Back button returns to the review", async () => {
    await onDiff();
    await page.getByRole("tab", { name: /Risks/ }).first().click();
    await page.getByRole("button", { name: /Edit risk rules/ }).click();
    await page.waitForURL(server.url("/settings/risk-rules"));
    await page.locator("#settings-risk-rules").waitFor();
    await page.waitForFunction(() => document.getElementById("settings-risk-rules") !== null);
    expect(await sectionInView("settings-risk-rules")).toBe(true);
    await page.getByRole("button", { name: "‹ Back to review" }).click();
    await page.waitForURL(server.url("/pr/1/diff"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens Export from its shortcut and the Log from the palette, and each Back button returns", async () => {
    await onDiff();
    await page.keyboard.press("ControlOrMeta+Shift+E");
    await page.waitForURL(server.url("/pr/1/export"));
    await page.keyboard.press("ControlOrMeta+k");
    await page.getByPlaceholder(/command|search/i).last().fill("Open the Log");
    await page.keyboard.press("Enter");
    await page.waitForURL(server.url("/pr/1/log"));
    await page.getByRole("button", { name: /Back/ }).first().click();
    await page.waitForURL(server.url("/pr/1/export"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("previews the exported review on the Export page and counts its items", async () => {
    await open("/pr/1/export");
    const view = page.getByRole("region", { name: "Export review" });
    await view.getByText("2 items").waitFor();
    expect(await view.locator(".ex-md").textContent()).toContain("Why does posting round before it converts?");
    expect(app.errors).toEqual([]);
  }, 60_000);
});

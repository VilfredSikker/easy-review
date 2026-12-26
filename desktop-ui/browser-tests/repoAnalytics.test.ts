import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";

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

async function open(path: string) {
  app = await openApp(browser, server, path, {
    scenario: { files: 3, lines: 2, tabs: 1, projects: [{ id: "ledger", remote: "northwind/ledger" }] },
  });
  page = app.page;
}

const panel = () => page.getByTestId("repo-home-panel-analytics");
const fetched = async () =>
  (await app.backend()).requests.filter((request) => request.cmd === "er_fetch" && request.kinds.includes("analytics"));
const touch = (days: number) =>
  page.evaluate(
    (window_days) =>
      (globalThis as unknown as { __fakeTouch(key: object): void }).__fakeTouch({
        kind: "analytics",
        remote: "northwind/ledger",
        window_days,
      }),
    days,
  );

describe("repo analytics page", () => {
  it("shows the range in the URL, and keeps it across a reload", async () => {
    await open("/repo/ledger/analytics");
    await panel().getByRole("cell", { name: "Handled by the caller" }).waitFor();
    expect(await page.getByRole("button", { name: "Last 30 days" }).getAttribute("aria-pressed")).toBe("true");
    await panel().getByRole("cell", { name: "4 of 30" }).waitFor();

    await page.getByRole("button", { name: "Last 7 days" }).click();
    await page.waitForURL(server.url("/repo/ledger/analytics?range=7"));
    await panel().getByRole("cell", { name: "4 of 7" }).waitFor();
    await page.reload();
    await panel().getByRole("cell", { name: "4 of 7" }).waitFor();
    expect((await fetched()).map((request) => request.windowDays)).toEqual([7]);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("holds its analytics only while it is shown", async () => {
    await open("/repo/ledger/memory");
    await page.getByTestId("repo-home-panel-memory").waitFor();
    expect(await fetched()).toEqual([]);
    await page.getByTestId("repo-tab-analytics").click();
    await panel().getByRole("cell", { name: "4 of 30" }).waitFor();
    await touch(30);
    await page.waitForFunction(
      () =>
        (globalThis as unknown as { __fakeBackend: { requests: { cmd: string; kinds: string[] }[] } }).__fakeBackend.requests.filter(
          (request) => request.cmd === "er_fetch" && request.kinds.includes("analytics"),
        ).length === 2,
    );

    await page.getByTestId("repo-tab-memory").click();
    await panel().waitFor({ state: "detached" });
    await touch(30);
    await page.waitForTimeout(300);
    expect((await fetched()).length).toBe(2);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("exports the shown range as a CSV file", async () => {
    await open("/repo/ledger/analytics?range=90");
    await panel().getByRole("cell", { name: "4 of 90" }).waitFor();
    const [download] = await Promise.all([
      page.waitForEvent("download"),
      page.getByRole("button", { name: "Export CSV" }).click(),
    ]);
    expect(download.suggestedFilename()).toBe("northwind-ledger-analytics-90d.csv");
    const body = readFileSync(await download.path(), "utf8");
    expect(body).toContain("northwind/ledger,90");
    expect(body).toContain("Default,90,8,75%,25%,6m,2h");
    expect(app.errors).toEqual([]);
  }, 60_000);
});

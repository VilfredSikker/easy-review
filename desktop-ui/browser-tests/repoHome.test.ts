import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";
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
  await browser?.close();
  await server?.stop();
});

afterEach(async () => {
  await page?.close();
});

const PROJECTS = [
  { id: "ledger", remote: "northwind/ledger" },
  { id: "scratch", remote: null },
];

async function open(path: string, scenario: Partial<FakeScenario> = {}) {
  app = await openApp(browser, server, path, { scenario: { files: 3, lines: 2, tabs: 1, projects: PROJECTS, ...scenario } });
  page = app.page;
}

const shown = () => page.getByTestId("repo-home");
const links = () => page.getByRole("tablist", { name: "Repo sections" }).getByRole("tab");
const labels = async () => (await links().allTextContents()).map((text) => text.trim());
const setupChecks = async (root = "/work/northwind/ledger") =>
  (await app.backend()).requests.filter((request) => request.command === "check_repo_setup" && request.root === root).length;

async function onOverview() {
  await open("/");
  await page.waitForURL(server.url("/pr/1/overview"));
  await page.getByRole("button", { name: "Repo home for ledger" }).waitFor();
}

describe("repo home pages", () => {
  it("opens on the chosen project, and Esc after Overview then Architecture returns to the page before it", async () => {
    await onOverview();
    await page.getByRole("button", { name: "Repo home for ledger" }).click();
    await page.waitForURL(server.url("/repo/ledger/overview"));
    await shown().waitFor();
    expect(await page.getByRole("heading", { level: 1 }).textContent()).toBe("northwind/ledger");
    expect(await labels()).toEqual(["Overview", "Architecture", "Knowledge", "Memory", "Analytics", "Activity", "Setup"]);
    expect(await page.getByTestId("view-bar").count()).toBe(0);
    await page.getByTestId("repo-home-panel-overview").waitFor();

    await page.getByTestId("repo-tab-architecture").click();
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    await page.getByTestId("repo-home-panel-architecture").waitFor();
    expect(await page.getByTestId("repo-tab-architecture").getAttribute("aria-selected")).toBe("true");

    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/pr/1/overview"));
    await shown().waitFor({ state: "detached" });
    await page.getByRole("tablist", { name: "Review views" }).waitFor();
    expect(await setupChecks()).toBe(1);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("lands a reopened project on the page it was left on", async () => {
    await onOverview();
    await page.getByRole("button", { name: "Repo home for ledger" }).click();
    await page.waitForURL(server.url("/repo/ledger/overview"));
    await page.getByTestId("repo-tab-memory").click();
    await page.waitForURL(server.url("/repo/ledger/memory"));
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/pr/1/overview"));
    await page.getByRole("button", { name: "Repo home for ledger" }).click();
    await page.waitForURL(server.url("/repo/ledger/memory"));
    await page.getByTestId("repo-home-panel-memory").waitFor();
    expect(await setupChecks()).toBe(2);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens with no tab open, and Esc leaves to the welcome page", async () => {
    await open("/repo/ledger/overview", { files: 0, lines: 0, tabs: 0 });
    await page.getByTestId("repo-home-panel-overview").waitFor();
    expect(await setupChecks()).toBe(1);
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/welcome"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("survives a reload on a deep page, and Back steps through its pages", async () => {
    await open("/repo/ledger/setup");
    await page.getByTestId("repo-home-panel-setup").waitFor();
    await page.reload();
    await page.getByTestId("repo-home-panel-setup").waitFor();
    await page.getByTestId("repo-tab-activity").click();
    await page.waitForURL(server.url("/repo/ledger/activity"));
    await page.goBack();
    await page.waitForURL(server.url("/repo/ledger/setup"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("replaces a removed project's URL and says so", async () => {
    await open("/repo/gone/memory");
    await page.getByText("That project was removed").waitFor();
    await page.waitForURL(server.url("/pr/1/overview"));
    expect(await setupChecks("/work/northwind/gone")).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("offers Architecture and Setup alone for a project without a remote", async () => {
    await onOverview();
    await page.getByRole("button", { name: "Repo home for scratch" }).click();
    await page.waitForURL(server.url("/repo/scratch/architecture"));
    expect(await labels()).toEqual(["Architecture", "Setup"]);
    await page.getByTestId("repo-home-panel-architecture").waitFor();
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens the Log from the palette on Repo Home, and Esc returns to Repo Home with no stale view behind", async () => {
    await onOverview();
    await page.getByRole("button", { name: "Repo home for ledger" }).click();
    await page.waitForURL(server.url("/repo/ledger/overview"));
    await page.keyboard.press("Control+k");
    await page.getByLabel("Search commands").fill("Open the Log");
    await page.getByRole("option", { name: /Open the Log/ }).first().click();
    await page.waitForURL(server.url("/pr/1/log"));
    await shown().waitFor({ state: "detached" });
    await page.getByRole("region", { name: "Log" }).waitFor();
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/overview"));
    await page.getByRole("region", { name: "Log" }).waitFor({ state: "detached" });
    await page.getByTestId("repo-home-panel-overview").waitFor();
    expect(app.errors).toEqual([]);
  }, 60_000);
});

describe("repo home memory", () => {
  it("leaves a Rejected row after Reject, and keeps the filter over a reload", async () => {
    await open("/repo/ledger/memory", { memory: [{ id: "m-1", text: "Totals are rounded once.", fromContributor: true }] });
    await page.getByTestId("memory-contributor").waitFor();
    expect(await page.getByRole("button", { name: "Keep all from your own reviews" }).count()).toBe(0);
    await page.getByRole("button", { name: "Reject", exact: true }).click();
    await page.getByRole("button", { name: "Rejected 1" }).waitFor();
    await page.getByTestId("memory-waiting").waitFor({ state: "detached" });
    await page.getByRole("button", { name: "Rejected 1" }).click();
    await page.waitForURL(server.url("/repo/ledger/memory?show=rejected"));
    await page.getByTestId("memory-rejected").getByText("Totals are rounded once.").waitFor();
    await page.reload();
    await page.getByTestId("memory-rejected").waitFor();
    expect(app.errors).toEqual([]);
  }, 60_000);
});

const requestCount = async () => (await app.backend()).requests.length;
const keysSince = async (from: number, cmd: string) =>
  (await app.backend()).requests.slice(from).filter((request) => request.cmd === cmd).flatMap((request) => request.keys);

describe("repo home memory subscriptions", () => {
  it("reads only memory beyond what the Setup page holds, and releases it on leaving", async () => {
    app = await openApp(browser, server, "/repo/ledger/setup", {
      scenario: { files: 3, lines: 2, tabs: 1, projects: PROJECTS },
      init: (opened) => opened.clock.install(),
    });
    page = app.page;
    await page.getByTestId("repo-home-panel-setup").waitFor();
    await page.clock.runFor(31_000);
    const beforeMemory = new Set(await keysSince(0, "er_fetch"));
    expect([...beforeMemory]).toEqual(expect.arrayContaining(["repo_head", "repo_setup"]));
    const onArrival = await requestCount();

    await page.getByTestId("repo-tab-memory").click();
    await page.getByRole("region", { name: "Kept" }).waitFor();
    await page.clock.runFor(31_000);
    const added = (await keysSince(onArrival, "er_fetch")).filter((key) => !beforeMemory.has(key));
    expect(added).toEqual(["memory:northwind/ledger"]);
    expect(await keysSince(onArrival, "er_versions")).toContain("memory:northwind/ledger");

    await page.getByTestId("repo-tab-setup").click();
    await page.getByTestId("repo-home-panel-setup").waitFor();
    await page.clock.runFor(31_000);
    const left = await requestCount();
    await page.evaluate(() => Reflect.get(window, "__fakeServicePush")({ kind: "memory", remote: "northwind/ledger" }));
    await page.clock.runFor(31_000);
    expect(await keysSince(left, "er_versions")).toContain("projects");
    expect(await keysSince(left, "er_versions")).not.toContain("memory:northwind/ledger");
    expect(await keysSince(left, "er_fetch")).not.toContain("memory:northwind/ledger");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("says so when the bulk keep matched nothing", async () => {
    await open("/repo/ledger/memory", { memory: [{ id: "m-1", text: "Totals are rounded once." }] });
    await page.getByRole("button", { name: "Keep all from your own reviews" }).click();
    await page.getByRole("status").filter({ hasText: "Nothing was kept" }).waitFor();
    expect(app.errors).toEqual([]);
  }, 60_000);
});

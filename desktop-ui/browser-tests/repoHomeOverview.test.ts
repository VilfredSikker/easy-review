import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { EVERYTHING_WAITING } from "../src/lib/repoHome/overviewFixtures";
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
    scenario: {
      files: 3,
      lines: 2,
      tabs: 1,
      projects: [{ id: "ledger", remote: "northwind/ledger" }],
      resources: EVERYTHING_WAITING,
    },
  });
  page = app.page;
}

const OWN_KEYS = ["knowledge", "memory", "analytics", "activity", "repo_findings"];

const fetched = async () =>
  (await app.backend()).requests.filter((request) => request.cmd === "er_fetch").flatMap((request) => request.kinds);

const proposals = () => page.getByTestId("overview-proposal");

describe("repo home overview", () => {
  it("removes a proposal once Keep has been pushed back", async () => {
    await open("/repo/ledger/overview");
    await proposals().first().waitFor();
    expect(await proposals().count()).toBe(2);
    expect(await proposals().nth(1).textContent()).toContain("Came from a contributor's PR");

    await proposals().first().getByRole("button", { name: "Keep", exact: true }).click();
    await page.getByText("gateway validates first").waitFor({ state: "detached" });
    expect(await proposals().count()).toBe(1);
    expect((await app.backend()).requests.map((request) => request.command)).toContain("memory_proposal");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("holds its keys only while it is shown", async () => {
    await open("/repo/ledger/setup");
    await page.getByTestId("repo-home-panel-setup").waitFor();
    expect((await fetched()).filter((kind) => OWN_KEYS.includes(kind))).toEqual([]);

    await page.getByTestId("repo-tab-overview").click();
    await proposals().first().waitFor();
    for (const kind of OWN_KEYS) expect(await fetched()).toContain(kind);

    await page.getByTestId("repo-tab-setup").click();
    await page.getByTestId("repo-home-panel-setup").waitFor();
    const before = (await fetched()).filter((kind) => kind === "memory").length;
    await page.evaluate(() => {
      const change = Reflect.get(window, "__fakeServiceChange") as (key: { kind: string; remote: string }) => void;
      change({ kind: "memory", remote: "northwind/ledger" });
    });
    await page.waitForTimeout(200);
    expect((await fetched()).filter((kind) => kind === "memory").length).toBe(before);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

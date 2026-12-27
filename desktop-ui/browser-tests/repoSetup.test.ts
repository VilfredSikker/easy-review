import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";
import { lastRun, settings } from "../src/lib/components/repoHome/setup/setupFixture";
import { plan, setup, summary } from "../src/lib/repoSetupFixture";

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

const ROOT = "/work/northwind/ledger";

async function open() {
  const held = setup({
    root: ROOT,
    status: "current",
    offer: false,
    plan: plan({ repo: "northwind/ledger", unchanged: true, agentCalls: 0 }),
    summary,
    lastRun: lastRun(),
    instructions: [{ path: "CLAUDE.md", status: "changed" }],
    settings: settings(),
  });
  app = await openApp(browser, server, "/repo/ledger/setup", {
    scenario: { files: 3, lines: 2, tabs: 1, projects: [{ id: "ledger", remote: "northwind/ledger" }], setups: { [ROOT]: held } },
  });
  page = app.page;
  await page.getByTestId("setup-run-line").waitFor();
}

const fetchesOfRoot = async () =>
  (await app.backend()).requests.filter((r) => r.cmd === "er_fetch" && r.keyRoots?.includes(ROOT) && r.kinds.includes("repo_setup"))
    .length;

const push = () => page.evaluate((root) => (Reflect.get(window, "__fakeSetupPush") as (r: string) => void)(root), ROOT);

describe("repo setup page", () => {
  it("shows the last run, the instruction files and the runtime the map needs", async () => {
    await open();
    expect(await page.getByRole("region", { name: "Last run" }).locator("tbody tr").count()).toBe(3);
    expect(await page.getByTestId("setup-step-note").textContent()).toBe("needs Node 18+ or Bun");
    expect(await page.getByRole("region", { name: "Instruction files" }).textContent()).toContain("Changed since setup");
    expect(await page.getByTestId("setup-risk-rules").getAttribute("href")).toBe("/settings/risk-rules");
    expect(await page.getByRole("checkbox").count()).toBe(3);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("saves a toggle as a setup settings command", async () => {
    await open();
    await page.getByRole("checkbox", { name: /An instruction file changes/ }).click();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { command: string | null }[] }).requests.some(
        (r) => r.command === "set_repo_setup_settings",
      ),
    );
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("reads its setup while drawn and stops after leaving Repo Home", async () => {
    await open();
    const drawn = await fetchesOfRoot();
    await push();
    await page.waitForTimeout(300);
    expect(await fetchesOfRoot()).toBe(drawn + 1);
    await page.keyboard.press("Escape");
    await page.getByTestId("repo-home").waitFor({ state: "detached" });
    const left = await fetchesOfRoot();
    await push();
    await page.waitForTimeout(300);
    expect(await fetchesOfRoot()).toBe(left);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

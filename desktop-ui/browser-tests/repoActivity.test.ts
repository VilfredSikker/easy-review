import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";
import type { FakeBackend, FakeScenario } from "./app/fakeBackend";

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

async function open(path: string, scenario: Partial<FakeScenario> = {}) {
  app = await openApp(browser, server, path, {
    scenario: { files: 3, lines: 2, tabs: 1, projects: [{ id: "ledger", remote: "northwind/ledger" }], journal: "entries", ...scenario },
  });
  page = app.page;
}

const fetches = async () => (await app.backend()).requests.filter((r) => r.cmd === "er_fetch" && r.kinds.includes("activity")).length;
const fetchedKinds = async () => [...new Set((await app.backend()).requests.filter((r) => r.cmd === "er_fetch").flatMap((r) => r.kinds))];
const journalChanges = () => page.evaluate(() => (window as unknown as { __fakeServiceJournal(): void }).__fakeServiceJournal());
const results = () => page.locator("[data-result]").allTextContents();

describe("repo home activity", () => {
  it("undoes a setup run after listing the skipped areas, and shows it undone", async () => {
    await open("/repo/ledger/activity");
    await page.getByRole("button", { name: "Setup ran" }).waitFor();
    expect(await results()).not.toContain("Undone");
    await page.getByRole("button", { name: "Undo this run" }).click();
    const dialog = page.getByRole("dialog", { name: "Undo this setup run" });
    expect(await dialog.getByTestId("undo-skipped").textContent()).toContain("Risk rules: changed since this run");
    await dialog.getByRole("button", { name: "Undo run" }).click();
    await dialog.waitFor({ state: "detached" });
    await page.locator("[data-result='undone']").waitFor();
    expect(await page.locator("[data-result='undone']").textContent()).toBe("Undone");
    expect(await page.getByRole("button", { name: "Undo this run" }).count()).toBe(0);
    expect((await app.backend()).requests.map((r) => r.command)).toContain("undo_setup_run");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("moves the day headings on at midnight", async () => {
    await open("/repo/ledger/activity");
    await page.clock.install({ time: new Date(2026, 11, 25, 12, 0) });
    await page.reload();
    await page.getByRole("heading", { name: "Today" }).waitFor();
    await page.clock.fastForward("13:00:00");
    await page.getByRole("heading", { name: "Yesterday" }).waitFor();
    expect(await page.getByRole("heading", { name: "Today" }).count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps filters in the URL across a reload", async () => {
    await open("/repo/ledger/activity");
    await page.getByRole("button", { name: "Setup ran" }).waitFor();
    await page.getByTestId("trigger-filters").getByRole("button", { name: /Automatic/ }).click();
    await page.waitForURL(server.url("/repo/ledger/activity?trigger=automatic"));
    expect(await results()).toEqual(["Applied"]);
    await page.reload();
    await page.getByText("Re-extracted the map").waitFor();
    expect(await page.getByRole("button", { name: "Setup ran" }).count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("offers a new journal over a damaged one", async () => {
    await open("/repo/ledger/activity", { journal: "damaged" });
    await page.getByTestId("journal-damaged").waitFor();
    await page.getByRole("button", { name: "Start a new journal" }).click();
    await page.getByRole("dialog", { name: "Start a new journal" }).getByRole("button", { name: "Start a new journal" }).click();
    await page.getByTestId("journal-damaged").waitFor({ state: "detached" });
    expect((await app.backend()).requests.map((r) => r.command)).toContain("reset_journal");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("holds the journal only while its page is shown", async () => {
    await open("/repo/ledger/setup");
    await page.getByTestId("repo-home-panel-setup").waitFor();
    expect(await fetches()).toBe(0);
    const layout = new Set(await fetchedKinds());
    await page.getByTestId("repo-tab-activity").click();
    await page.getByRole("button", { name: "Setup ran" }).waitFor();
    expect((await fetchedKinds()).filter((kind) => !layout.has(kind))).toEqual(["activity"]);
    const shown = await fetches();
    await journalChanges();
    await page.waitForFunction(
      (before) =>
        (window as unknown as { __fakeBackend: FakeBackend }).__fakeBackend.requests.filter(
          (r) => r.cmd === "er_fetch" && r.kinds.includes("activity"),
        ).length > before,
      shown,
    );
    await page.getByTestId("repo-tab-setup").click();
    await page.getByTestId("repo-home-panel-setup").waitFor();
    const left = await fetches();
    await journalChanges();
    await page.getByTestId("repo-tab-memory").click();
    await page.getByTestId("repo-home-panel-memory").waitFor();
    expect(await fetches()).toBe(left);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

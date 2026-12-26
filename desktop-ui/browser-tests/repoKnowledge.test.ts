import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { knowledge } from "../src/lib/components/repoHome/knowledge/knowledgeFixture";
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
    scenario: { files: 3, lines: 2, tabs: 1, projects: [{ id: "ledger", remote: "northwind/ledger" }], knowledge: knowledge() },
  });
  page = app.page;
  await page.getByTestId("knowledge-detail").waitFor();
}

const chip = (name: string) => page.getByRole("group", { name: "Filter docs" }).getByRole("button", { name });
const knowledgeRequests = async (cmd: "er_fetch" | "er_versions", since = 0) =>
  (await app.backend()).requests.slice(since).filter((request) => request.cmd === cmd && request.kinds.includes("knowledge")).length;
const pushKnowledge = () =>
  page.evaluate(() =>
    (window as unknown as { __fakePush: (key: object) => void }).__fakePush({
      kind: "knowledge", remote: "northwind/ledger", root: "/work/northwind/ledger",
    }),
  );

describe("repo home knowledge page", () => {
  it("moves a doc to Current on Mark as checked", async () => {
    await open("/repo/ledger/knowledge");
    expect(await page.getByTestId("knowledge-state-storage-layer").textContent()).toBe("Out of date");
    await chip("Current 1").waitFor();

    await page.getByRole("button", { name: "Mark as checked" }).click();
    await chip("Current 2").click();
    await page.waitForURL(server.url("/repo/ledger/knowledge?filter=current"));
    await page.getByTestId("knowledge-doc-storage-layer").waitFor();
    expect(await page.getByTestId("knowledge-state-storage-layer").textContent()).toBe("Current");
    expect(await chip("Out of date 0").count()).toBe(1);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps the chosen doc and filter over a reload", async () => {
    await open("/repo/ledger/knowledge");
    await chip("Aging 1").click();
    await page.getByTestId("knowledge-doc-payments").click();
    await page.waitForURL(server.url("/repo/ledger/knowledge/payments?filter=aging"));
    await page.reload();
    await page.getByRole("heading", { name: "Payments flow" }).waitFor();
    expect(await chip("Aging 1").getAttribute("aria-pressed")).toBe("true");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("fetches knowledge while the page is open and releases it on leaving", async () => {
    await open("/repo/ledger/knowledge");
    const held = await knowledgeRequests("er_fetch");
    expect(held).toBeGreaterThan(0);
    await pushKnowledge();
    expect(await knowledgeRequests("er_fetch")).toBe(held + 1);

    await page.getByTestId("repo-tab-memory").click();
    await page.getByTestId("repo-home-panel-memory").waitFor();
    const left = (await app.backend()).requests.length;
    await pushKnowledge();
    expect(await knowledgeRequests("er_fetch", left)).toBe(0);
    expect(await knowledgeRequests("er_versions", left)).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("drops a failed action's error when another doc is chosen", async () => {
    await open("/repo/ledger/knowledge");
    await page.evaluate(() => (window as unknown as { __fakeControl: { refuse(): void } }).__fakeControl.refuse());
    await page.getByRole("button", { name: "Mark as checked" }).click();
    await page.getByRole("alert").waitFor();
    await page.getByTestId("knowledge-doc-payments").click();
    await page.getByRole("heading", { name: "Payments flow" }).waitFor();
    expect(await page.getByRole("alert").count()).toBe(0);
  }, 60_000);
});

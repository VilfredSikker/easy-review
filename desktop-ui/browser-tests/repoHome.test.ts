import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const root = new URL("..", import.meta.url).pathname;

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await createServer({
    root,
    configFile: `${root}vite.config.ts`,
    logLevel: "silent",
    server: { port: 0, strictPort: false, hmr: false },
  });
  await server.listen();
  browser = await chromium.launch({ headless: true });
  await warmUp();
}, 180_000);

async function load(target: Page) {
  const { port } = server.httpServer!.address() as { port: number };
  await target.goto(`http://localhost:${port}/browser-tests/repoHome/index.html`);
  await target.waitForFunction(() => "harnessReady" in window, null, { timeout: 30_000 });
}

async function warmUp() {
  for (let attempt = 0; attempt < 4; attempt++) {
    const first = await browser.newPage();
    const ready = await load(first).then(
      () => true,
      () => false,
    );
    await first.waitForTimeout(2_000);
    await first.close();
    if (ready) return;
  }
}

afterAll(async () => {
  await browser?.close();
  await server?.close();
});

beforeEach(async () => {
  await page?.close();
  page = await browser.newPage({ viewport: { width: 1400, height: 800 } });
  await load(page);
  await page.getByRole("button", { name: "Repo home for ledger" }).waitFor();
}, 60_000);

const shown = () => page.getByTestId("repo-home");
const tabs = () => page.getByRole("tablist", { name: "Repo sections" }).getByRole("tab");
const sent = () =>
  page.evaluate(() =>
    (Reflect.get(window, "calls") as { cmd: string; args: { command?: unknown } }[])
      .filter((made) => made.cmd === "er_send")
      .map((made) => made.args.command),
  );

describe("repo home", () => {
  it("opens on the chosen project with no tab open, and Esc returns to the previous view", async () => {
    expect(await shown().count()).toBe(0);
    await page.getByRole("button", { name: "Repo home for ledger" }).click();
    await shown().waitFor();
    expect(await page.getByRole("heading", { level: 1 }).textContent()).toBe("northwind/ledger");
    expect((await tabs().allTextContents()).map((text) => text.trim())).toEqual([
      "Overview",
      "Architecture",
      "Knowledge",
      "Memory",
      "Analytics",
      "Activity",
      "Setup",
    ]);
    expect(await page.getByTestId("review-button").count()).toBe(0);
    expect(await sent()).toContainEqual({ kind: "check_repo_setup", root: "/work/northwind/ledger", fresh: false });

    await page.getByTestId("repo-tab-memory").click();
    await page.getByTestId("repo-home-panel-memory").waitFor();

    await page.keyboard.press("Escape");
    await shown().waitFor({ state: "detached" });
    await page.getByRole("tablist", { name: "Review views" }).waitFor();
  }, 30_000);

  it("returns to the Inbox when it was opened from there", async () => {
    const inbox = page.getByRole("button", { name: "Inbox", exact: true });
    await inbox.click();
    await page.getByRole("button", { name: "Repo home for ledger" }).click();
    await shown().waitFor();
    await page.keyboard.press("Escape");
    await shown().waitFor({ state: "detached" });
    expect(await inbox.getAttribute("aria-current")).toBe("page");
  }, 30_000);

  it("offers Architecture and Setup alone for a project without a remote", async () => {
    await page.getByRole("button", { name: "Repo home for scratch" }).click();
    await shown().waitFor();
    expect((await tabs().allTextContents()).map((text) => text.trim())).toEqual(["Architecture", "Setup"]);
    await page.getByTestId("repo-home-panel-architecture").waitFor();
  }, 30_000);
});

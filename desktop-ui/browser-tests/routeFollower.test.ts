import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, tourModeSendCount, type AppPage, type DistServer } from "./app/harness";
import type { FakeScenario } from "./app/fakeBackend";

let server: DistServer;
let browser: Browser;
let app: AppPage;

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
  await app?.page.close();
});

describe("the route follower in the built app", () => {
  it("replaces / with /welcome when no tab is open", async () => {
    app = await openApp(browser, server, "/", { scenario: { files: 0, lines: 0, tabs: 0 } });
    await app.page.waitForURL(server.url("/welcome"));
    expect(await app.page.evaluate(() => history.length)).toBe(2);
    expect(app.errors).toEqual([]);
  });

  it("replaces / with the active tab's Overview, drawn by the review block", async () => {
    app = await openApp(browser, server, "/", { scenario: { files: 3, lines: 2, tabs: 1 } });
    await app.page.waitForURL(server.url("/pr/1/overview"));
    await app.page.locator('[data-testid="review-layer-overview"]').waitFor();
    expect(await app.page.evaluate(() => history.length)).toBe(2);
    expect(app.errors).toEqual([]);
  });

  it("follows a tab the service selects on its own to that tab's Overview", async () => {
    app = await openApp(browser, server, "/", { scenario: { files: 3, lines: 2, tabs: 2 } });
    await app.page.waitForURL(server.url("/pr/1/overview"));
    await app.page.evaluate(() => (Reflect.get(window, "__fakeServiceSelect") as (key: number) => void)(2));
    await app.page.waitForURL(server.url("/pr/2/overview"));
    expect(app.errors).toEqual([]);
  });
});

const TWO: FakeScenario = { files: 3, lines: 2, tabs: 2 };

async function start(path = "/", scenario: FakeScenario = TWO): Promise<Page> {
  app = await openApp(browser, server, path, { scenario });
  return app.page;
}

const historyLength = (page: Page) => page.evaluate(() => history.length);
const call = (page: Page, name: string, ...args: unknown[]) =>
  page.evaluate(
    ([fn, rest]) => (Reflect.get(window, fn as string) as (...a: unknown[]) => void)(...(rest as unknown[])),
    [name, args] as const,
  );
const sent = (page: Page) =>
  page.evaluate(() => (Reflect.get(window, "__fakeBackend") as { sent: Record<string, unknown>[] }).sent);
const fetchedKinds = (page: Page) =>
  page.evaluate(() =>
    (Reflect.get(window, "__fakeBackend") as { requests: { cmd: string; kinds: string[] }[] }).requests
      .filter((r) => r.cmd === "er_fetch")
      .flatMap((r) => r.kinds),
  );

async function follow(page: Page, path: string) {
  await page.evaluate((to) => {
    const link = document.createElement("a");
    link.href = to;
    link.textContent = "northwind link";
    document.body.append(link);
    link.click();
    link.remove();
  }, path);
  await page.waitForURL(server.url(path));
}

async function onOverview(page: Page, tab = 1) {
  await page.waitForURL(server.url(`/pr/${tab}/overview`));
  await page.locator('[data-testid="review-layer-overview"]').waitFor();
}

describe("the route follower and the tab layout", () => {
  it("pushes the URL when the menu moves to the next tab", async () => {
    const page = await start();
    await onOverview(page);
    const before = await historyLength(page);
    await call(page, "__fakeServiceSelect", 2);
    await page.waitForURL(server.url("/pr/2/overview"));
    expect(await historyLength(page)).toBe(before + 1);
    expect(app.errors).toEqual([]);
  });

  it("replaces the URL with no toast when the menu closes the shown tab", async () => {
    const page = await start();
    await onOverview(page);
    const before = await historyLength(page);
    await call(page, "__fakeServiceClose", 1);
    await page.waitForURL(server.url("/pr/2/overview"));
    expect(await historyLength(page)).toBe(before);
    expect(await page.getByText("That tab is closed").count()).toBe(0);
    expect(app.errors).toEqual([]);
  });

  it("replaces the URL with no toast when the strip closes the shown tab", async () => {
    const page = await start();
    await onOverview(page);
    const before = await historyLength(page);
    await page.getByRole("button", { name: "Close tab northwind ledger" }).click();
    await page.waitForURL(server.url("/pr/2/overview"));
    expect(await historyLength(page)).toBe(before);
    expect(await page.getByText("That tab is closed").count()).toBe(0);
    expect((await sent(page)).filter((c) => c.kind === "close_tab")).toEqual([{ kind: "close_tab", key: 1 }]);
    expect(app.errors).toEqual([]);
  });

  it("replaces the URL with the new key on the same page when the service replaces the tab", async () => {
    const page = await start();
    await onOverview(page);
    await page.keyboard.press("3");
    await page.waitForURL(server.url("/pr/1/diff"));
    const before = await historyLength(page);
    await call(page, "__fakeServiceReplace", 1, 4);
    await page.waitForURL(server.url("/pr/4/diff"));
    expect(await historyLength(page)).toBe(before);
    expect(app.errors).toEqual([]);
  });

  it("replaces a reload onto a closed tab and toasts", async () => {
    const page = await start("/pr/9/diff");
    await onOverview(page);
    await page.getByText("That tab is closed").waitFor();
    expect(app.errors).toEqual([]);
  });

  it("replaces Back onto a closed tab and toasts", async () => {
    const page = await start();
    await onOverview(page);
    await page.locator(".wtab").nth(1).click();
    await onOverview(page, 2);
    await call(page, "__fakeServiceClose", 1);
    await page.waitForFunction(() => document.querySelectorAll(".wtab").length === 1);
    await page.goBack();
    await page.getByText("That tab is closed").waitFor();
    await onOverview(page, 2);
    expect(app.errors).toEqual([]);
  });

  it("pushes a strip click and a Cmd+digit to that tab", async () => {
    const page = await start();
    await onOverview(page);
    const before = await historyLength(page);
    await page.locator(".wtab").nth(1).click();
    await onOverview(page, 2);
    expect(await historyLength(page)).toBe(before + 1);
    await page.mouse.click(600, 400);
    await page.keyboard.press("ControlOrMeta+1");
    await onOverview(page, 1);
    expect(await historyLength(page)).toBe(before + 2);
    expect((await sent(page)).filter((c) => c.kind === "select_tab")).toEqual([
      { kind: "select_tab", key: 2 },
      { kind: "select_tab", key: 1 },
    ]);
    expect(app.errors).toEqual([]);
  });

  it("ignores a stale tabs push while its own select is pending", async () => {
    const page = await start();
    await onOverview(page);
    await page.evaluate(() => (Reflect.get(window, "__fakeControl") as { hold(): void }).hold());
    await page.locator(".wtab").nth(1).click();
    await page.waitForURL(server.url("/pr/2/overview"));
    await call(page, "__fakeServiceChange", { kind: "tabs" });
    await page.waitForTimeout(150);
    expect(new URL(page.url()).pathname).toBe("/pr/2/overview");
    await page.evaluate(() => (Reflect.get(window, "__fakeControl") as { release(): void }).release());
    await page.waitForFunction(() => (Reflect.get(window, "__fakeBackend") as { active: number }).active === 2);
    await page.waitForTimeout(150);
    expect(new URL(page.url()).pathname).toBe("/pr/2/overview");
    expect(app.errors).toEqual([]);
  });

  it("keeps a reader who moved to Settings there when their pending select is refused", async () => {
    const page = await start();
    await onOverview(page);
    await page.evaluate(() => {
      const control = Reflect.get(window, "__fakeControl") as { hold(): void; refuse(): void };
      control.hold();
      control.refuse();
    });
    await page.locator(".wtab").nth(1).click();
    await page.waitForURL(server.url("/pr/2/overview"));
    await follow(page, "/settings");
    await page.evaluate(() => (Reflect.get(window, "__fakeControl") as { release(): void }).release());
    await page.getByText("The tab did not open").waitFor();
    expect(new URL(page.url()).pathname).toBe("/settings");
    expect(app.errors).toEqual([]);
  });

  it("stays on Settings when the active tab changes", async () => {
    const page = await start();
    await onOverview(page);
    await follow(page, "/settings");
    await call(page, "__fakeServiceSelect", 2);
    await page.waitForFunction(() => document.querySelector(".wtab.on")?.textContent?.includes("invoices") ?? false);
    expect(new URL(page.url()).pathname).toBe("/settings");
    expect(app.errors).toEqual([]);
  });

  it("goes to the new tab's Log when the tab switches on a Log page", async () => {
    const page = await start("/pr/1/log");
    await page.locator('section[aria-label="Log"]').waitFor();
    await call(page, "__fakeServiceSelect", 2);
    await page.waitForURL(server.url("/pr/2/log"));
    await page.locator('section[aria-label="Log"]').waitFor();
    expect(app.errors).toEqual([]);
  });

  it("fetches log(tab) only while the Log page is shown", async () => {
    const page = await start();
    await onOverview(page);
    expect((await fetchedKinds(page)).filter((k) => k === "log")).toEqual([]);
    await follow(page, "/pr/1/log");
    await page.locator('section[aria-label="Log"]').waitFor();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { kinds: string[] }[] }).requests.some((r) => r.kinds.includes("log")),
    );
    await page.getByRole("button", { name: "‹ Back" }).click();
    await onOverview(page);
    await page.waitForTimeout(50);
    await call(page, "__fakeServiceChange", { kind: "log", tab: 1 });
    await page.waitForTimeout(150);
    expect((await fetchedKinds(page)).filter((k) => k === "log")).toEqual(["log"]);
    expect(app.errors).toEqual([]);
  });

  it("normalises a PR tab found in Tour with exactly one set_mode to its PR diff", async () => {
    const page = await start("/", { files: 3, lines: 2, tabs: 2, tourTabs: [1], prTabs: true });
    await onOverview(page);
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { sent: { kind: string }[] }).sent.some((c) => c.kind === "set_diff_mode"),
    );
    await page.locator(".wtab").nth(1).click();
    await onOverview(page, 2);
    await page.locator(".wtab").nth(0).click();
    await onOverview(page, 1);
    await page.waitForTimeout(150);
    expect((await sent(page)).filter((c) => c.kind === "set_diff_mode")).toEqual([
      { kind: "set_diff_mode", tab: 1, mode: "pr_diff", prNumber: 41 },
    ]);
    expect(app.errors).toEqual([]);
  });

  it("keeps a PR tab the reader left on Tour on the Tour page across an Inbox round trip, with no mode send", async () => {
    const page = await start("/", { files: 3, lines: 2, tabs: 2, prTabs: true });
    await onOverview(page);
    await page.keyboard.press("2");
    await page.waitForURL(server.url("/pr/1/tour"));
    await page.locator('[data-testid="view-tab-tour"][aria-selected="true"]').waitFor();
    await page.locator('[data-list="tour"] [data-row-idx]').first().waitFor();
    const modeSends = async () => (await sent(page)).filter((c) => c.kind === "set_diff_mode");
    const modeOf = () => page.evaluate(() => (Reflect.get(window, "__fakeBackend") as { modes: Record<number, string> }).modes[1]);
    const mode = await modeOf();
    await page.locator('button[title="Inbox"]').click();
    await page.waitForURL(server.url("/inbox"));
    await page.locator(".wtab").nth(1).click();
    await onOverview(page, 2);
    await page.waitForTimeout(150);
    await page.locator(".wtab").nth(0).click();
    await page.waitForURL(server.url("/pr/1/tour"));
    await page.locator('[data-testid="view-tab-tour"][aria-selected="true"]').waitFor();
    await page.waitForTimeout(150);
    expect(await modeSends()).toEqual([]);
    expect(await modeOf()).toBe(mode);
    expect(app.errors).toEqual([]);
  });

  it("keeps one tab layout mounted across tab switches", async () => {
    const page = await start();
    await onOverview(page);
    await page.locator('[data-testid="tab-layout"]').evaluate((el) => Reflect.set(el, "__northwindMark", 1));
    await call(page, "__fakeServiceSelect", 2);
    await onOverview(page, 2);
    await page.locator(".wtab").nth(0).click();
    await onOverview(page, 1);
    expect(await page.locator('[data-testid="tab-layout"]').count()).toBe(1);
    expect(await page.locator('[data-testid="tab-layout"]').evaluate((el) => Reflect.get(el, "__northwindMark"))).toBe(1);
    expect(app.errors).toEqual([]);
  });
});

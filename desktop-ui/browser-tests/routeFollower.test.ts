import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";

let server: DistServer;
let browser: Browser;
let app: AppPage;

beforeAll(async () => {
  server = serveDist(builtDist());
  browser = await chromium.launch({ headless: true });
}, 300_000);

afterAll(async () => {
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

  it("follows a tab the service selects on its own, keeping the page", async () => {
    app = await openApp(browser, server, "/", { scenario: { files: 3, lines: 2, tabs: 2 } });
    await app.page.waitForURL(server.url("/pr/1/overview"));
    await app.page.evaluate(() => (Reflect.get(window, "__fakeServiceSelect") as (key: number) => void)(2));
    await app.page.waitForURL(server.url("/pr/2/overview"));
    expect(app.errors).toEqual([]);
  });
});

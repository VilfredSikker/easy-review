import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser } from "playwright";
import { builtDist, openApp, serveDist, type DistServer } from "./app/harness";

let server: DistServer;
let browser: Browser;

beforeAll(async () => {
  server = serveDist(builtDist());
  browser = await chromium.launch({ headless: true });
}, 300_000);

afterAll(async () => {
  await browser?.close();
  await server?.stop();
});

describe("the commit list under the Diff file tree", () => {
  it("stays collapsed across Overview and another tab, and opens again from the keyboard", async () => {
    const app = await openApp(browser, server, "/pr/1/diff", {
      scenario: { files: 3, lines: 2, tabs: 2, prTabs: true, commits: 3 },
    });
    const { page } = app;
    const toggle = page.getByRole("button", { name: "Commits 3" });
    const row = page.getByRole("button", { name: /Post ledger batch 2/ });
    const views = page.getByRole("tablist", { name: "Review views" });
    await row.waitFor();
    expect(await toggle.getAttribute("aria-expanded")).toBe("true");

    await toggle.click();
    await row.waitFor({ state: "hidden" });
    expect(await toggle.getAttribute("aria-expanded")).toBe("false");
    await page.getByRole("button", { name: /All changes/ }).waitFor();
    await page.getByRole("switch", { name: "Mark lines" }).click();
    expect(await page.getByRole("switch", { name: "Mark lines" }).getAttribute("aria-checked")).toBe("true");

    await views.getByRole("tab", { name: /Overview/ }).click();
    await page.waitForURL(server.url("/pr/1/overview"));
    await views.getByRole("tab", { name: /Diff/ }).click();
    await page.waitForURL(/\/pr\/1\/diff/);
    await toggle.waitFor();
    expect(await toggle.getAttribute("aria-expanded")).toBe("false");
    expect(await row.isVisible()).toBe(false);

    await toggle.focus();
    await page.keyboard.press("Enter");
    await row.waitFor();
    await page.keyboard.press("Space");
    await row.waitFor({ state: "hidden" });
    await page.keyboard.press("Space");
    await row.waitFor();
    expect(app.errors).toEqual([]);
    await page.close();
  }, 60_000);

  it("names the selected commit in the header only while collapsed", async () => {
    const app = await openApp(browser, server, "/pr/1/diff", {
      scenario: { files: 3, lines: 2, tabs: 1, prTabs: true, commits: 3, selectedCommit: 1 },
    });
    const { page } = app;
    const toggle = page.getByRole("button", { name: /^Commits 3/ });
    const compact = toggle.getByTestId("selected-commit");
    await toggle.waitFor();
    expect(await compact.count()).toBe(0);
    await toggle.click();
    await compact.waitFor();
    expect((await compact.textContent())?.trim()).toBe("2a2b3c4");
    await toggle.click();
    await compact.waitFor({ state: "detached" });
    expect(app.errors).toEqual([]);
    await page.close();
  }, 60_000);
});

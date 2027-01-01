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

describe("opening a file when $EDITOR runs in a terminal", () => {
  it("names the editor and opens the same file in VS Code from the toast", async () => {
    const app = await openApp(browser, server, "/pr/1/diff", {
      scenario: { files: 3, lines: 2, tabs: 1, prTabs: true, terminalEditor: "vim" },
    });
    const { page } = app;
    await page.getByRole("button", { name: "Open in editor" }).first().click();
    const offer = page.getByRole("button", { name: "Open in VS Code" });
    await offer.waitFor();
    await page.getByText("$EDITOR vim runs in a terminal", { exact: false }).waitFor();
    if (process.env.ER_SOURCE_OPEN_SHOT) await page.screenshot({ path: process.env.ER_SOURCE_OPEN_SHOT });

    await offer.click();
    const opens = async () =>
      (await app.backend()).requests.map((r) => r.cmd).filter((cmd) => cmd === "open_source" || cmd === "open_in_vscode");
    for (let i = 0; i < 50 && (await opens()).length < 2; i++) await page.waitForTimeout(50);
    expect(await opens()).toEqual(["open_source", "open_in_vscode"]);
    expect(app.errors).toEqual([]);
    await page.close();
  }, 60_000);
});

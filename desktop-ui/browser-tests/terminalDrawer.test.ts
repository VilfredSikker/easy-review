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
    configFile: `${root}vite.base.ts`,
    logLevel: "silent",
    server: { port: 0, strictPort: false, hmr: false },
  });
  await server.listen();
  browser = await chromium.launch({ headless: true });
}, 60_000);

afterAll(async () => {
  await browser?.close();
  await server?.close();
});

type Shells = Record<string, { cwd: string; typed: string }>;
const call = <T>(name: string, ...args: unknown[]): Promise<T> =>
  page.evaluate(([fn, rest]) => Reflect.get(window, fn as string)(...(rest as unknown[])), [name, args]);
const calls = (cmd: string) =>
  page.evaluate(
    (name) =>
      (Reflect.get(window, "calls") as { cmd: string; args: Record<string, unknown> }[])
        .filter((made) => made.cmd === name)
        .map((made) => made.args),
    cmd,
  );
const typedIn = async (cwd: string) =>
  Object.values(await call<Shells>("shells"))
    .filter((shell) => shell.cwd === cwd)
    .map((shell) => shell.typed);

async function type(text: string) {
  await page.locator(".xterm-helper-textarea").focus();
  await page.keyboard.type(text);
  await page.waitForTimeout(200);
}

beforeEach(async () => {
  await page?.close();
  page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
  const { port } = server.httpServer!.address() as { port: number };
  await page.goto(`http://localhost:${port}/browser-tests/terminalDrawer/index.html`);
  await page.waitForFunction(() => "harnessReady" in window, null, { timeout: 30_000 });
  await page.waitForFunction(() => document.querySelector(".xterm-helper-textarea") !== null);
  await page.waitForTimeout(200);
}, 60_000);

describe("terminal drawer", () => {
  it("types into the shell of the tab shown after a tab before it closes", async () => {
    await type("in-a");
    await call("setTabs", [[11, "/b"]], 11);
    await page.waitForTimeout(300);
    await type("in-b");
    expect(await typedIn("/a")).toEqual(["in-a"]);
    expect(await typedIn("/b")).toEqual(["in-b"]);
  }, 30_000);

  it("keeps a tab's shell when the tabs are reordered", async () => {
    await type("one");
    await call("setTabs", [[11, "/b"], [10, "/a"]], 10);
    await page.waitForTimeout(300);
    await type("two");
    expect(await typedIn("/a")).toEqual(["onetwo"]);
  }, 30_000);

  it("opens the shell of the last tab shown when tabs switch faster than it mounts", async () => {
    await page.evaluate(async () => {
      const setTabs = Reflect.get(window, "setTabs") as (rows: [number, string][], active: number) => void;
      const rows: [number, string][] = [[10, "/a"], [11, "/b"], [12, "/c"]];
      setTabs(rows, 11);
      while (document.querySelector("[role=tab]")?.textContent?.includes("· b") !== true) await Promise.resolve();
      setTabs(rows, 12);
    });
    await page.waitForTimeout(500);
    await type("in-c");
    expect(await typedIn("/c")).toEqual(["in-c"]);
    expect(await typedIn("/b")).toEqual([]);
  }, 30_000);

  it("opens in the branch's worktree before the tab's diff and worktrees arrive", async () => {
    await call("checkOut", "tab-11", "/a/worktrees/feature");
    await call("showBranch", "");
    await call("setTabs", [[10, "/a"], [11, "/a"]], 11);
    await page.waitForTimeout(500);
    await type("reset");
    expect(await typedIn("/a/worktrees/feature")).toEqual(["reset"]);
    expect(await typedIn("/a")).toEqual([""]);
    expect(await page.getByRole("tab").textContent()).toContain("· feature");
  }, 30_000);

  it("says when the shell it shows again is not in the branch's folder any more", async () => {
    const rows: [number, string][] = [[10, "/a"], [11, "/b"]];
    expect(await page.getByRole("status").count()).toBe(0);
    await call("setTabs", rows, 11);
    await page.waitForTimeout(300);
    await call("checkOut", "tab-10", "/moved");
    await call("setTabs", rows, 10);
    await page.getByRole("status").waitFor({ timeout: 5_000 });
    expect(await page.getByRole("status").textContent()).toContain("Shell is in /a, the branch is now in /moved");
    expect(await page.getByRole("tab").textContent()).toContain("· a");
  }, 30_000);

  it("names no other folder when the shell's branch is checked out nowhere", async () => {
    const rows: [number, string][] = [[10, "/a"], [11, "/a"]];
    await call("checkOut", "tab-11", "/a/worktrees/feature");
    await call("setTabs", rows, 11);
    await page.waitForTimeout(300);
    await call("setTabs", rows, 10);
    await page.waitForTimeout(300);
    await call("checkOut", "tab-11", null);
    await call("setTabs", rows, 11);
    await page.waitForTimeout(500);
    expect((await calls("terminal_spawn")).filter((made) => made.sessionId === "tab-11").length).toBe(2);
    expect(await page.getByRole("tab").textContent()).toContain("· feature");
    expect(await page.getByRole("status").count()).toBe(0);
  }, 30_000);

  it("leaves a shell that opened after its tab was left, and closes one that was ended", async () => {
    const rows: [number, string][] = [[10, "/a"], [11, "/b"], [12, "/c"]];
    await call("holdSpawn");
    await call("setTabs", rows, 11);
    await page.waitForTimeout(300);
    await call("setTabs", rows, 12);
    await page.waitForTimeout(300);
    await page.getByRole("button", { name: "End session" }).click();
    await page.waitForTimeout(300);
    await call("releaseSpawn");
    await page.waitForTimeout(300);
    const after = async (id: string) => {
      const made = await page.evaluate(() => Reflect.get(window, "calls") as { cmd: string; args: { sessionId: string } }[]);
      return made.filter((one) => one.args.sessionId === id).map((one) => one.cmd).at(-1);
    };
    expect(await after("tab-11")).toBe("terminal_detach");
    expect(await after("tab-12")).toBe("terminal_close");
  }, 30_000);

  it("inserts the checkout command with the branch name quoted", async () => {
    await page.getByRole("button", { name: /^Insert/ }).click();
    await page.waitForTimeout(200);
    expect(await typedIn("/a")).toEqual(["git checkout 'a;touch$IFS|x'"]);
  }, 30_000);

  it("offers the checkout command only once the shell has started", async () => {
    await call("holdSpawn");
    await call("setTabs", [[10, "/a"], [11, "/b"]], 11);
    await page.waitForTimeout(300);
    const insert = page.getByRole("button", { name: /^Insert/ });
    expect(await insert.isDisabled()).toBe(true);
    await call("releaseSpawn");
    await page.waitForTimeout(300);
    expect(await insert.isDisabled()).toBe(false);
  }, 30_000);

  it("acknowledges the output it has drawn and detaches when another tab shows", async () => {
    const chunk = Array.from({ length: 8192 }, () => 97);
    for (let sent = 0; sent < 8; sent++) await call("output", "tab-10", chunk);
    await page.waitForTimeout(500);
    const acks = await calls("terminal_ack");
    expect(acks.map((ack) => ack.sessionId)).toEqual(["tab-10", "tab-10"]);
    expect(acks.reduce((total, ack) => total + (ack.bytes as number), 0)).toBe(8 * 8192);

    await call("setTabs", [[10, "/a"], [11, "/b"]], 11);
    await page.waitForTimeout(300);
    expect(await calls("terminal_detach")).toEqual([{ sessionId: "tab-10" }]);
  }, 30_000);

  it("shows a spawn failure and starts the shell on Retry", async () => {
    await call("failSpawn");
    await call("setTabs", [[10, "/a"], [11, "/b"]], 11);
    await page.getByRole("alert").waitFor();
    expect(await page.getByRole("alert").textContent()).toContain("no shell here");
    await page.getByRole("button", { name: "Retry" }).click();
    await page.waitForTimeout(500);
    await type("again");
    expect(await typedIn("/b")).toEqual(["again"]);
    expect(await page.getByRole("alert").count()).toBe(0);
  }, 30_000);
});

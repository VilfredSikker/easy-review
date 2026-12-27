import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";
import type { FakeScenario } from "./app/fakeBackend";
import { archEdge, archFinding, LEDGER_ROOT, ledgerMap, ledgerOverlay } from "../src/lib/components/repoHome/architecture/archFixture";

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

const MAP_KEY = { kind: "arch_map", remote: "northwind/ledger", root: LEDGER_ROOT };

async function open(map: object = ledgerMap, extra: Partial<FakeScenario> = {}) {
  app = await openApp(browser, server, "/repo/ledger/architecture", {
    scenario: {
      files: 3, lines: 2, tabs: 1, projects: [{ id: "ledger", remote: "northwind/ledger" }],
      arch: { map, overlays: { 421: ledgerOverlay } }, ...extra,
    },
  });
  page = app.page;
  await page.getByTestId("arch-graph").waitFor();
}

const tile = (id: string) => page.locator(`[data-testid="arch-tile"][data-part="${id}"]`);
const fetched = async (kind: string) =>
  (await app.backend()).requests.filter((request) => request.cmd === "er_fetch" && request.kinds.includes(kind)).length;
const sent = async (command: string) =>
  (await app.backend()).requests.filter((request) => request.command === command && request.root === LEDGER_ROOT).length;

describe("repo architecture page", () => {
  it("draws the ledger parts in layer rows with the port bypass dashed", async () => {
    await open();
    expect(await page.getByTestId("arch-row-label").allTextContents()).toEqual([
      "Front ends", "Service", "Domain", "Storage", "Outside systems",
    ]);
    expect(await page.getByTestId("arch-tile").count()).toBe(9);
    expect(await page.locator('[data-testid="arch-edge"][data-bypass="true"]').count()).toBe(1);
    expect(await tile("web").textContent()).toContain("312 files");
    expect(await page.getByTestId("arch-status").textContent()).toBe("Map extracted at 4f2c9a1 · no agent involved");
    expect(await page.getByTestId("arch-findings").textContent()).toContain("Reaches x-svc-stripe without going through payments");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("dashes the call a port bypass names by its edge, whatever its wording says", async () => {
    await open({
      ...ledgerMap,
      findings: [
        archFinding({
          kind: "port_bypass",
          summary: "Mobile app reaches Stripe without going through payments, its declared port.",
          parts: ["mobile", "payments"],
          edge: { from: "mobile", to: "x-svc-stripe" },
          port: "payments",
          declared: true,
        }),
      ],
    });
    const dashed = page.locator('[data-testid="arch-edge"][data-bypass="true"]');
    expect(await dashed.count()).toBe(1);
    expect(await dashed.locator("title").textContent()).toContain("around its port");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("turns the PR overlay on and off, offering only PRs whose head is here", async () => {
    await open();
    expect(await fetched("arch_overlay")).toBe(0);
    const picker = page.getByTestId("arch-pr-overlay");
    expect(await picker.locator('option[value="433"]').isDisabled()).toBe(true);
    expect(await picker.locator('option[value="433"]').textContent()).toContain("open the PR to fetch it");

    await picker.selectOption("421");
    await page.waitForSelector('[data-testid="arch-tile"][data-part="payments"][data-tone="changed"]');
    expect(await tile("payments").textContent()).toContain("changed in PR #421");
    expect(await tile("web").getAttribute("data-tone")).toBe("importing");
    expect(await page.locator('[data-testid="arch-edge"][data-added="true"]').count()).toBe(1);
    expect(await page.getByTestId("arch-review-gets").textContent()).toContain("PR #421 changes payments and API service");
    expect(await fetched("arch_overlay")).toBeGreaterThan(0);

    await picker.selectOption("");
    await page.waitForSelector('[data-testid="arch-tile"][data-part="payments"][data-tone="plain"]');
    expect(await tile("payments").textContent()).toContain("77 files");
    expect(await page.locator('[data-testid="arch-edge"][data-added="true"]').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("shows doc freshness and asks for the release compare once", async () => {
    await open();
    await page.getByRole("button", { name: "Doc freshness" }).click();
    expect(await page.getByRole("button", { name: "Doc freshness" }).getAttribute("aria-pressed")).toBe("true");
    expect(await tile("ledger-store").textContent()).toContain("doc out of date");
    expect(await tile("web").textContent()).toContain("no doc");

    const release = page.getByRole("button", { name: "Main vs release/v1.0.0" });
    await release.click();
    await page.getByText("Extracting release/v1.0.0…").waitFor();
    await release.click();
    await release.click();
    expect(await sent("compare_arch")).toBe(1);

    await page.getByRole("button", { name: "Extract again" }).click();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { command: string | null }[] }).requests.some((r) => r.command === "extract_arch"),
    );
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("renders a part named like markup as text", async () => {
    const hostile = '<img src=x onerror="window.__pwned=1">';
    await open({
      ...ledgerMap,
      parts: [{ ...ledgerMap.parts[0], id: "<b>web</b>", label: hostile }, ...ledgerMap.parts.slice(1)],
      edges: [archEdge("<b>web</b>", "api", 1)],
      findings: [archFinding({ kind: "central_part", summary: hostile, parts: ["<b>web</b>"], paths: [hostile] })],
    });
    const named = tile("<b>web</b>");
    expect((await named.locator("span").first().textContent())?.trim()).toBe(hostile);
    expect(await page.getByTestId("repo-home-panel-architecture").locator("img, b").count()).toBe(0);
    expect(await page.getByTestId("arch-findings").textContent()).toContain(hostile);
    expect(await page.evaluate(() => Reflect.get(window, "__pwned"))).toBeUndefined();
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("holds only its own keys, and leaving releases them", async () => {
    await open();
    const kinds = new Set((await app.backend()).requests.filter((r) => r.cmd === "er_fetch").flatMap((r) => r.kinds));
    for (const other of ["knowledge", "memory", "activity", "analytics", "repo_findings", "arch_overlay"]) expect(kinds.has(other)).toBe(false);

    const before = await fetched("arch_map");
    await page.evaluate((key) => (Reflect.get(window, "__fakePush") as (k: object) => void)(key), MAP_KEY);
    await page.waitForFunction(
      (count) =>
        (Reflect.get(window, "__fakeBackend") as { requests: { cmd: string; kinds: string[] }[] }).requests.filter(
          (r) => r.cmd === "er_fetch" && r.kinds.includes("arch_map"),
        ).length > count,
      before,
    );

    await page.getByTestId("repo-tab-setup").click();
    await page.waitForURL(server.url("/repo/ledger/setup"));
    await page.getByTestId("repo-home-panel-setup").waitFor();
    const left = await fetched("arch_map");
    await page.evaluate((key) => (Reflect.get(window, "__fakePush") as (k: object) => void)(key), MAP_KEY);
    await page.waitForTimeout(300);
    expect(await fetched("arch_map")).toBe(left);
    expect(app.errors).toEqual([]);
  }, 60_000);
});

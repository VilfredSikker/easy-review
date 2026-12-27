import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";
import type { FakeScenario } from "./app/fakeBackend";
import { LEDGER_ROOT, ledgerLargeMap, ledgerMap, ledgerOverlay } from "../src/lib/components/repoHome/architecture/archFixture";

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
const metaRows = (id: string) => tile(id).getByTestId("arch-tile-meta").allTextContents();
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
    expect(await metaRows("web")).toEqual(["312 files"]);
    expect(await page.getByTestId("arch-status").textContent()).toBe("Map extracted at 4f2c9a1 · no agent involved");
    expect(await page.getByTestId("arch-findings").textContent()).toContain("Reaches x-svc-stripe without going through payments");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens fitted, zooms with the buttons, keys and wheel, pans by dragging and fits again", async () => {
    await open();
    const zoom = page.getByTestId("arch-zoom");
    const world = page.getByTestId("arch-world");
    const fitted = await zoom.textContent();
    const fittedAt = await world.getAttribute("transform");
    const canvas = await page.getByTestId("arch-graph").boundingBox();
    for (const id of ["web", "mobile", "x-svc-postgres"]) {
      const box = await tile(id).boundingBox();
      expect(box!.x).toBeGreaterThanOrEqual(canvas!.x);
      expect(box!.x + box!.width).toBeLessThanOrEqual(canvas!.x + canvas!.width);
      expect(box!.y + box!.height).toBeLessThanOrEqual(canvas!.y + canvas!.height);
    }
    expect(await page.getByTestId("arch-minimap").count()).toBe(0);

    await page.getByRole("button", { name: "Zoom in" }).click();
    await page.getByRole("button", { name: "Zoom in" }).click();
    expect(await zoom.textContent()).not.toBe(fitted);
    await page.getByTestId("arch-minimap").waitFor();

    await page.keyboard.press("0");
    expect(await world.getAttribute("transform")).toBe(fittedAt);
    await page.keyboard.press("=");
    expect(await zoom.textContent()).not.toBe(fitted);
    await page.getByTestId("arch-fit").click();
    expect(await world.getAttribute("transform")).toBe(fittedAt);

    const centre = { x: canvas!.x + canvas!.width / 2, y: canvas!.y + canvas!.height / 2 };
    await page.mouse.move(centre.x, centre.y);
    await page.mouse.wheel(0, -300);
    await page.waitForFunction((before) => document.querySelector('[data-testid="arch-world"]')?.getAttribute("transform") !== before, fittedAt);
    const zoomed = await world.getAttribute("transform");

    await page.mouse.move(centre.x, centre.y);
    await page.mouse.down();
    await page.mouse.move(centre.x + 80, centre.y + 40, { steps: 4 });
    await page.mouse.up();
    const panned = await world.getAttribute("transform");
    expect(panned).not.toBe(zoomed);
    expect(panned?.endsWith(zoomed!.slice(zoomed!.indexOf("scale")))).toBe(true);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("fits a 40-part map, wrapping its widest layer inside its band", async () => {
    await open(ledgerLargeMap);
    expect(await page.getByTestId("arch-tile").count()).toBe(41);
    expect(await page.getByTestId("arch-edge").count()).toBe(ledgerLargeMap.edges.length);
    const canvas = await page.getByTestId("arch-graph").boundingBox();
    const boxes = await page.getByTestId("arch-tile").evaluateAll((all) => all.map((held) => held.getBoundingClientRect().toJSON() as DOMRect));
    for (const box of boxes) {
      expect(box.left).toBeGreaterThanOrEqual(canvas!.x);
      expect(box.right).toBeLessThanOrEqual(canvas!.x + canvas!.width);
      expect(box.bottom).toBeLessThanOrEqual(canvas!.y + canvas!.height);
    }
    const rows = await page.evaluate(() => {
      const ids = ["accounts", "invoicing", "payments", "refunds", "reconciliation", "reporting", "notifications", "auth", "fx-rates", "audit-log", "search"];
      return new Set(ids.map((id) => document.querySelector(`[data-testid="arch-tile"][data-part="${id}"]`)?.getAttribute("transform")?.split(" ")[1])).size;
    });
    expect(rows).toBe(2);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("fits a 120-part map over 12 layers, even below the usual zoom floor", async () => {
    const layers = Array.from({ length: 12 }, (_, at) => `Layer ${at + 1}`);
    const parts = layers.flatMap((layer, band) =>
      Array.from({ length: 10 }, (_, at) => ({ id: `l${band}-p${at}`, label: `ledger ${band}.${at}`, layer, files: 4, docId: null, docFreshness: null })),
    );
    const edges = parts.slice(10).map((held, at) => ({ from: parts[at].id, to: held.id, references: 1 }));
    await open({ ...ledgerMap, parts, edges, findings: [] });
    expect(await page.getByTestId("arch-tile").count()).toBe(120);
    expect(Number((await page.getByTestId("arch-zoom").textContent())!.replace("%", ""))).toBeLessThan(25);
    const canvas = await page.getByTestId("arch-graph").boundingBox();
    const boxes = await page.getByTestId("arch-tile").evaluateAll((all) => all.map((held) => held.getBoundingClientRect().toJSON() as DOMRect));
    for (const box of boxes) {
      expect(box.left).toBeGreaterThanOrEqual(canvas!.x);
      expect(box.right).toBeLessThanOrEqual(canvas!.x + canvas!.width);
      expect(box.top).toBeGreaterThanOrEqual(canvas!.y);
      expect(box.bottom).toBeLessThanOrEqual(canvas!.y + canvas!.height);
    }
    expect(await page.getByTestId("arch-minimap").count()).toBe(0);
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
    expect(await metaRows("payments")).toEqual(["changed in PR #421"]);
    expect(await page.getByText("Green: calls it adds. Red dashed: a call that skips the declared port.").count()).toBe(1);
    expect(await tile("web").getAttribute("data-tone")).toBe("importing");

    await page.getByRole("button", { name: "Doc freshness" }).click();
    await page.waitForFunction(() => document.querySelectorAll('[data-part="payments"] [data-testid="arch-tile-meta"]').length === 2);
    expect(await metaRows("payments")).toEqual(["changed in PR #421", "doc aging"]);
    expect(await metaRows("web")).toEqual(["imports a change", "no doc"]);
    const fills = await tile("payments").getByTestId("arch-tile-meta").evaluateAll((rows) => rows.map((row) => (row as SVGElement).style.fill));
    expect(fills).toEqual(["var(--color-risk-med)", "var(--color-warning)"]);
    const rowBoxes = await tile("payments").getByTestId("arch-tile-meta").evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().toJSON() as DOMRect));
    const tileBox = await tile("payments").locator("rect").boundingBox();
    expect(rowBoxes[0].bottom).toBeLessThanOrEqual(rowBoxes[1].top + 1);
    expect(rowBoxes[1].bottom).toBeLessThanOrEqual(tileBox!.y + tileBox!.height);
    await page.getByRole("button", { name: "Doc freshness" }).click();
    expect(await page.locator('[data-testid="arch-edge"][data-added="true"]').count()).toBe(1);
    expect(await page.getByTestId("arch-review-gets").textContent()).toContain("PR #421 changes payments and API service");
    expect(await fetched("arch_overlay")).toBeGreaterThan(0);

    await picker.selectOption("");
    await page.waitForSelector('[data-testid="arch-tile"][data-part="payments"][data-tone="plain"]');
    expect(await metaRows("payments")).toEqual(["77 files"]);
    expect(await page.locator('[data-testid="arch-edge"][data-added="true"]').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("shows doc freshness and asks for the release compare once", async () => {
    await open();
    await page.getByRole("button", { name: "Doc freshness" }).click();
    expect(await page.getByRole("button", { name: "Doc freshness" }).getAttribute("aria-pressed")).toBe("true");
    expect(await metaRows("ledger-store")).toEqual(["doc out of date"]);
    expect(await metaRows("web")).toEqual(["no doc"]);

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
      edges: [{ from: "<b>web</b>", to: "api", references: 1 }],
      findings: [{ kind: "central_part", summary: hostile, parts: ["<b>web</b>"], paths: [hostile], checkFirst: false }],
    });
    const named = tile("<b>web</b>");
    expect(await named.locator("text").first().textContent()).toBe(`${hostile.slice(0, 19)}…`);
    expect(await named.locator("title").textContent()).toContain(hostile);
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

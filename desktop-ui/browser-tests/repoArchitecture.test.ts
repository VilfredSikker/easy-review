import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Locator, type Page } from "playwright";
import { builtDist, openApp, serveDist, type AppPage, type DistServer } from "./app/harness";
import type { FakeScenario } from "./app/fakeBackend";
import {
  archEdge,
  archFinding,
  LEDGER_ROOT,
  ledgerCompare,
  ledgerFiles,
  ledgerInside,
  ledgerLargeMap,
  ledgerMap,
  ledgerOverlay,
  ledgerPrOverlay,
} from "../src/lib/components/repoHome/architecture/archFixture";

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

async function open(map: object = ledgerMap, extra: Partial<FakeScenario> = {}, path = "/repo/ledger/architecture", ready = "arch-graph") {
  app = await openApp(browser, server, path, {
    scenario: {
      files: 3, lines: 2, tabs: 1, projects: [{ id: "ledger", remote: "northwind/ledger" }],
      arch: { map, overlays: { 421: ledgerOverlay } }, ...extra,
    },
  });
  page = app.page;
  await page.getByTestId(ready).waitFor();
}

const tile = (id: string) => page.locator(`[data-testid="arch-tile"][data-part="${id}"]`);
const sidebars = () => page.locator('aside:not([data-testid="arch-panel"])').count();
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
    expect(await page.getByTestId("arch-findings").textContent()).toContain("Mobile app reaches Stripe without going through payments, its declared port.");
    expect(await page.getByTestId("arch-findings").textContent()).toContain("Skips a declared port");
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
    const dashed = page.locator('[data-testid="arch-call"]:has([data-testid="arch-edge"][data-bypass="true"])');
    expect(await dashed.count()).toBe(1);
    expect(await dashed.getAttribute("data-call-to")).toBe("x-svc-stripe");
    expect(await dashed.locator("title").textContent()).toContain("around its port");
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
      Array.from({ length: 10 }, (_, at) => ({ id: `l${band}-p${at}`, label: `ledger ${band}.${at}`, layer, rank: band, files: 4, paths: [], docId: null, docFreshness: null, docCommitsSince: null })),
    );
    const edges = parts.slice(10).map((held, at) => archEdge(parts[at].id, held.id, 1));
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

  it("turns the PR lens on and off, offering only PRs whose head is here", async () => {
    await open();
    expect(await fetched("arch_overlay")).toBe(0);
    expect(await page.getByTestId("arch-pr-overlay").count()).toBe(0);

    await page.getByRole("button", { name: "Compare to a PR" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture?lens=pr&pr=421"));
    const picker = page.getByTestId("arch-pr-overlay");
    expect(await picker.locator('option[value="433"]').isDisabled()).toBe(true);
    expect(await picker.locator('option[value="433"]').textContent()).toContain("open the PR to fetch it");
    await page.waitForSelector('[data-testid="arch-tile"][data-part="payments"][data-tone="changed"]');
    expect(await metaRows("payments")).toEqual(["changed, 6 files"]);
    expect(await tile("web").getAttribute("data-tone")).toBe("importing");
    expect(await page.getByTestId("arch-legend").textContent()).toContain("Changed by the PR");
    expect(await page.locator('[data-testid="arch-edge"][data-added="true"]').count()).toBe(1);
    expect(await page.getByTestId("arch-review-gets").textContent()).toContain("PR #421 changes payments and API service");
    expect(await fetched("arch_overlay")).toBeGreaterThan(0);

    await tile("payments").click();
    expect(await page.getByTestId("arch-part-panel").textContent()).toContain("Changed in PR #421");

    await page.getByRole("button", { name: "Map", exact: true }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    await page.waitForSelector('[data-testid="arch-tile"][data-part="payments"][data-tone="plain"]');
    expect(await metaRows("payments")).toEqual(["77 files"]);
    expect(await page.locator('[data-testid="arch-edge"][data-added="true"]').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("draws what a PR adds, breaks and removes, and jumps to each from the change strip", async () => {
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: ledgerPrOverlay } } }, "/repo/ledger/architecture?lens=pr&pr=421");
    await page.waitForSelector('[data-testid="arch-tile"][data-part="refund-queue"][data-tone="new"]');
    expect(await page.getByTestId("arch-strip-say").textContent()).toBe(
      "PR #421 adds 1 part and 4 calls, removes 1 call and changes 2 parts. It breaks 2 rules and fixes 1.",
    );
    expect(await tile("refund-queue").getByTestId("arch-tile-new").count()).toBe(1);
    expect(await metaRows("refund-queue")).toEqual(["new in #421, 9 files"]);
    expect(await page.getByTestId("arch-edge-breaks").count()).toBe(2);
    expect(await page.locator('[data-testid="arch-edge"][data-gone="true"]').count()).toBe(1);
    expect(await page.getByTestId("arch-edge-removed").count()).toBe(1);
    const panel = page.getByTestId("arch-change-panel");
    expect(await panel.getByTestId("arch-change-commits").textContent()).toBe("head c0ffee1 against base 4f2c9a1");
    expect(await panel.getByTestId("arch-change-break").count()).toBe(2);
    expect(await panel.getByTestId("arch-change-fix").textContent()).toContain("Mobile app no longer calls Stripe around payments.");
    expect(await panel.getByTestId("arch-change-check").textContent()).toContain("Nothing reaches src/payments/legacy-refunds after this PR.");
    expect(await page.getByTestId("arch-legend").textContent()).toContain("New call that breaks a rule");
    expect(await page.getByTestId("arch-legend").textContent()).toContain("Goes up a layer");
    const tones = await panel.evaluate((root) => {
      const color = (id: string, side: "color" | "borderLeftColor") => {
        const found = root.querySelector(`[data-testid="${id}"]`);
        return found ? getComputedStyle(found)[side] : null;
      };
      return {
        breaks: [color("arch-change-heading-breaks", "color"), color("arch-change-break", "borderLeftColor")],
        fixes: [color("arch-change-heading-fixes", "color"), color("arch-change-fix", "borderLeftColor")],
        checks: [color("arch-change-heading-checks", "color"), color("arch-change-check", "borderLeftColor")],
      };
    });
    for (const [heading, border] of Object.values(tones)) {
      expect(heading).not.toBeNull();
      expect(heading).toBe(border);
    }

    await page.getByTestId("arch-strip-item").first().click();
    await page.waitForURL((url) => url.searchParams.get("edge") === "refund-queue>x-svc-stripe");
    expect(await page.getByTestId("arch-strip-item").first().getAttribute("aria-pressed")).toBe("true");
    expect(await page.getByTestId("arch-call-panel").textContent()).toContain("new in #421");

    await page.getByTestId("arch-strip-item").filter({ hasText: "fixes a skipped port" }).click();
    await page.waitForURL((url) => url.searchParams.get("edge") === "mobile>x-svc-stripe");
    expect(await page.getByTestId("arch-call-panel").textContent()).toContain("Fixes a rule break");

    await page.getByTestId("arch-strip-item").filter({ hasText: /^\+refund-queue$/ }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture/refund-queue?lens=pr&pr=421"));
    expect(await page.getByTestId("arch-part-panel").textContent()).toContain("New in PR #421");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps the map drawn while a PR is read, warns when the map is older than its base, and opens a PR not fetched", async () => {
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: { ...ledgerOverlay, extracting: true } } } }, "/repo/ledger/architecture?lens=pr&pr=421");
    await page.getByText("Reading PR #421 at c0ffee1 against its base 4f2c9a1. This takes up to a minute.").waitFor();
    expect(await page.getByTestId("arch-tile").count()).toBe(9);
    expect(await page.getByTestId("arch-reading").textContent()).toContain("The map stays as it is until the PR is read.");
    await page.close();

    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: { ...ledgerOverlay, mergeBase: "7d3e5b2a90", mapBehind: 4 } } } }, "/repo/ledger/architecture?lens=pr&pr=421");
    const stale = page.getByTestId("arch-stale");
    expect(await stale.textContent()).toContain("drawn at 4f2c9a1, and PR #421 branched from 7d3e5b2, 4 commits later");
    await stale.getByRole("button", { name: "Show it anyway" }).click();
    expect(await page.getByTestId("arch-stale").count()).toBe(0);
    await page.close();

    await open(ledgerMap, {}, "/repo/ledger/architecture?lens=pr&pr=433", "arch-unfetched");
    const unfetched = page.getByTestId("arch-unfetched");
    expect(await unfetched.textContent()).toContain("PR #433's head is not in this clone");
    expect(await page.getByTestId("arch-strip").count()).toBe(0);
    await unfetched.getByRole("button", { name: "Open PR #433" }).click();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { command: string | null }[] }).requests.some((r) => r.command === "open_pr_review"),
    );
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("says a PR that changes only files no part covers moves nothing on the map", async () => {
    const quiet = { ...ledgerOverlay, touched: [], importing: [], newEdges: [], changed: [], unowned: ["docs/setup.md", "README.md"] };
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: quiet } } }, "/repo/ledger/architecture?lens=pr&pr=421");
    expect(await page.getByTestId("arch-strip-say").textContent()).toBe(
      "PR #421 changes only files no part covers: docs/setup.md, README.md. Nothing on the map moves.",
    );
    expect(await page.getByTestId("arch-strip-item").count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("offers to extract or import when there is no map, and to check again when there is no runtime", async () => {
    const empty = { ...ledgerMap, commit: null, parts: [], edges: [], findings: [], prs: [], release: null };
    await open(empty, {}, "/repo/ledger/architecture", "arch-no-map");
    const none = page.getByTestId("arch-no-map");
    expect(await none.getByRole("heading").textContent()).toBe("No map of northwind/ledger yet");
    expect(await none.getByRole("button", { name: "Import architecture.json" }).count()).toBe(1);
    expect(await page.getByTestId("arch-panel").isHidden()).toBe(true);
    await none.getByRole("button", { name: "Extract the map" }).click();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { command: string | null }[] }).requests.some((r) => r.command === "extract_arch"),
    );
    await page.close();

    await open({ ...empty, runtime: "missing", error: "er Map needs Node 18 or later, or Bun, on PATH" }, {}, "/repo/ledger/architecture", "arch-no-runtime");
    const missing = page.getByTestId("arch-no-runtime");
    expect(await missing.getByRole("heading").textContent()).toBe("er Map needs Node 18 or later, or Bun");
    expect(await missing.getByRole("button", { name: "Import architecture.json" }).count()).toBe(1);
    expect(await page.getByTestId("arch-runtime").count()).toBe(0);
    expect(await page.getByTestId("arch-error").count()).toBe(0);
    await missing.getByRole("button", { name: "Check again" }).click();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { command: string | null }[] }).requests.some((r) => r.command === "extract_arch"),
    );
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps the toolbar, chips and change strip to the design at 1440 wide", async () => {
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: ledgerPrOverlay } } }, "/repo/ledger/architecture?lens=pr&pr=421");
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.waitForSelector('[data-testid="arch-tile"][data-part="refund-queue"][data-tone="new"]');
    const box = async (testid: string, within: Page | Locator = page) => (await within.getByTestId(testid).first().boundingBox())!;
    const middle = (held: { y: number; height: number }) => held.y + held.height / 2;

    expect(await page.getByTestId("arch-graph").getByTestId("arch-zoom-controls").count()).toBe(0);
    const legend = page.getByTestId("arch-legend");
    expect(await legend.textContent()).toContain("Goes up a layer");
    expect(await legend.evaluate((el) => [...el.children].every((item) => item.getBoundingClientRect().right <= el.getBoundingClientRect().right + 0.5))).toBe(true);
    const zoom = await box("arch-zoom-controls");
    const full = await box("arch-full-enter");
    expect(Math.abs(middle(zoom) - middle(full))).toBeLessThan(2);
    expect(zoom.x + zoom.width).toBeLessThanOrEqual(full.x);
    expect(zoom.y + zoom.height).toBeLessThanOrEqual((await box("arch-graph")).y);
    expect(Math.abs(middle(await box("arch-lenses")) - middle(full))).toBeLessThan(2);

    expect(await page.getByTestId("arch-finding-chip").filter({ hasText: "Goes up a layer" }).count()).toBe(1);
    const rows = await page.getByTestId("arch-chips").locator("button").evaluateAll((all) => all.map((el) => Math.round(el.getBoundingClientRect().top)));
    expect(new Set(rows).size).toBe(1);
    expect(Math.abs(middle(await box("arch-map-stamp")) - middle(await box("arch-layer-chip")))).toBeLessThan(2);
    expect(await page.getByTestId("arch-map-stamp").locator(".sr-only").textContent()).toBe("Map at 4f2c9a1");
    expect(Math.round((await box("arch-map-stamp-label")).y)).toBe(Math.round((await box("arch-map-stamp")).y));

    const items = page.getByTestId("arch-strip-items");
    expect(await items.getAttribute("data-after")).toBe("true");
    expect(await items.evaluate((el) => getComputedStyle(el).maskImage)).toContain("gradient");
    await items.evaluate((el) => (el.scrollLeft = el.scrollWidth));
    await page.waitForSelector('[data-testid="arch-strip-items"][data-after="false"][data-before="true"]');

    expect((await page.getByTestId("arch-change-panel").locator("span").first().textContent())?.trim()).toBe("This tab's PR");

    const badge = await box("arch-tile-new", tile("refund-queue"));
    const flag = await box("arch-tile-flag", tile("refund-queue"));
    expect(flag.x + flag.width <= badge.x || flag.x >= badge.x + badge.width || flag.y + flag.height <= badge.y || flag.y >= badge.y + badge.height).toBe(true);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("wraps the toolbar rather than run its end off a narrow window", async () => {
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: ledgerPrOverlay } } }, "/repo/ledger/architecture?lens=pr&pr=421");
    await page.setViewportSize({ width: 1100, height: 900 });
    await page.waitForSelector('[data-testid="arch-tile"][data-part="refund-queue"][data-tone="new"]');
    const inside = async (testid: string) => {
      const held = (await page.getByTestId(testid).first().boundingBox())!;
      expect(held.x).toBeGreaterThanOrEqual(0);
      expect(held.x + held.width).toBeLessThanOrEqual(1100);
    };
    await inside("arch-zoom-controls");
    await inside("arch-full-enter");
    await page.getByTestId("arch-full-enter").click();
    await page.waitForSelector('[data-testid="arch-full-exit"]');
    await inside("arch-zoom-controls");
    await inside("arch-full-exit");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("fades the release lens's unchanged calls as the PR lens does", async () => {
    await open({ ...ledgerMap, compare: ledgerCompare }, {}, "/repo/ledger/architecture?lens=release");
    await page.waitForSelector('[data-testid="arch-tile"][data-part="batch"][data-tone="gone"]');
    const opacity = (from: string, to: string) =>
      page.locator(`[data-testid="arch-call"][data-call-from="${from}"][data-call-to="${to}"]`).evaluate((el) => getComputedStyle(el).opacity);
    expect(await opacity("web", "api")).toBe("0.45");
    expect(await opacity("mobile", "api")).toBe("1");
    expect(await opacity("mobile", "x-svc-stripe")).toBe("1");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("says the layers finding as counts, with none when nothing goes up", async () => {
    await open();
    expect(await page.getByTestId("arch-panel").textContent()).toContain("of 152 references, none go up a layer and 4% go sideways");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("draws the part gone since the release as a ghost in its old layer", async () => {
    await open({ ...ledgerMap, compare: ledgerCompare }, {}, "/repo/ledger/architecture?lens=release");
    await page.waitForSelector('[data-testid="arch-tile"][data-part="batch"][data-tone="gone"]');
    expect(await metaRows("batch")).toEqual(["gone since v1.0.0"]);
    expect(await tile("payments").getAttribute("data-tone")).toBe("moved");
    expect(await page.getByTestId("arch-strip-say").textContent()).toBe(
      "Since release/v1.0.0: 1 part new, 1 gone, 1 moved layer, 1 call new, 1 call gone. 1 new rule break.",
    );
    expect(await page.getByTestId("arch-change-panel").textContent()).toContain("Main against release/v1.0.0");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("shows doc freshness and asks for the release compare once", async () => {
    await open();
    await page.getByRole("button", { name: "Doc freshness" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture?lens=docs"));
    expect(await page.getByRole("button", { name: "Doc freshness" }).getAttribute("aria-pressed")).toBe("true");
    expect(await metaRows("ledger-store")).toEqual(["doc out of date"]);
    expect(await metaRows("web")).toEqual(["no doc"]);

    const release = page.getByRole("button", { name: "Since release/v1.0.0" });
    await release.click();
    await page.getByText("Extracting release/v1.0.0…").waitFor();
    await release.click();
    await page.getByRole("button", { name: "Doc freshness" }).click();
    await release.click();
    await page.waitForURL(server.url("/repo/ledger/architecture?lens=release"));
    expect(await sent("compare_arch")).toBe(1);

    await page.getByRole("button", { name: "Extract again" }).click();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { command: string | null }[] }).requests.some((r) => r.command === "extract_arch"),
    );
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("selects a part, dims what it does not touch, widens to its chain and closes on Escape", async () => {
    await open();
    await tile("api").click();
    await page.waitForURL(server.url("/repo/ledger/architecture/api"));
    const panel = page.getByTestId("arch-part-panel");
    expect(await panel.getAttribute("data-part")).toBe("api");
    expect(await panel.textContent()).toContain("Calls 2 parts");
    expect(await panel.textContent()).toContain("Called by 3 parts");
    expect(await tile("api").getAttribute("class")).toContain("sel");
    expect(await tile("ledger-store").getAttribute("class")).toContain("dim");
    expect(await tile("web").getAttribute("class")).not.toContain("dim");

    await page.getByRole("button", { name: "What it reaches" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture/api?trace=down"));
    expect(await tile("ledger-store").getAttribute("class")).not.toContain("dim");
    expect(await tile("web").getAttribute("class")).toContain("dim");

    await page.getByRole("link", { name: /api-service/ }).waitFor();
    expect(await page.getByTestId("arch-panel-doc").getAttribute("href")).toBe("/repo/ledger/knowledge/api-service");

    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    await page.getByTestId("arch-overview").waitFor();
    expect(await tile("ledger-store").getAttribute("class")).not.toContain("dim");
    await page.goBack();
    await page.waitForURL(server.url("/repo/ledger/architecture/api?trace=down"));
    await page.goBack();
    await page.waitForURL(server.url("/repo/ledger/architecture/api"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens a call from the URL and names the rule it breaks", async () => {
    await open(ledgerMap, {}, "/repo/ledger/architecture?edge=mobile%3Ex-svc-stripe");
    const panel = page.getByTestId("arch-call-panel");
    await panel.waitFor();
    expect(await page.getByTestId("arch-call-title").textContent()).toBe("Mobile app → Stripe");
    expect(await page.getByTestId("arch-call-rule").textContent()).toContain("Stripe's declared port is payments");
    expect(await page.getByTestId("arch-call-site").allTextContents()).toEqual(["src/mobile/checkout.ts:42", "src/mobile/refund.ts:17"]);
    expect(await page.locator('[data-testid="arch-call"][data-call-from="mobile"][data-call-to="x-svc-stripe"]').getAttribute("class")).toContain("sel");
    expect(await tile("cli").getAttribute("class")).toContain("dim");

    await page.getByRole("button", { name: "Go to Mobile app" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture/mobile"));
    await page.getByTestId("arch-panel-call").filter({ hasText: "API service" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture?edge=mobile%3Eapi"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("shows a part's paths, its doc's stamp age and its findings' paths, and offers to draft a doc", async () => {
    await open(ledgerMap, {}, "/repo/ledger/architecture/ledger-store");
    const panel = page.getByTestId("arch-part-panel");
    await panel.waitFor();
    expect(await page.getByTestId("arch-panel-paths").textContent()).toBe("src/ledger-store/**");
    expect(await page.getByTestId("arch-panel-stamp").textContent()).toBe("stamped 31 commits ago");
    expect(await page.getByTestId("arch-finding-paths").textContent()).toBe("src/ledger-store/legacy/a.tssrc/ledger-store/legacy/b.ts and 1 more");

    await tile("web").click();
    await page.waitForURL(server.url("/repo/ledger/architecture/web"));
    expect(await page.getByTestId("arch-panel-draft").getAttribute("href")).toBe("/repo/ledger/knowledge");
    expect(await page.getByTestId("arch-panel-meta").textContent()).toContain("id web");

    await tile("x-svc-stripe").click();
    await page.waitForURL(server.url("/repo/ledger/architecture/x-svc-stripe"));
    expect(await page.getByTestId("arch-panel-port").textContent()).toContain("Declared port: payments.");
    expect(await panel.locator("h2").textContent()).toBe("Stripe");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("keeps a doc's id whole above its stamp, and names every part a system's port is declared on", async () => {
    const ports = [...ledgerMap.ports, { system: "x-svc-stripe", part: "api" }];
    const parts = ledgerMap.parts.map((held) => (held.id === "ledger-store" ? { ...held, docId: "ledger-store-and-its-migrations" } : held));
    await open({ ...ledgerMap, parts, ports }, {}, "/repo/ledger/architecture/ledger-store");
    const id = page.getByTestId("arch-panel-doc-id");
    await id.waitFor();
    const [idBox, stampBox] = await Promise.all([id.boundingBox(), page.getByTestId("arch-panel-stamp").boundingBox()]);
    expect(stampBox!.y).toBeGreaterThanOrEqual(idBox!.y + idBox!.height - 1);
    expect(await id.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    expect((await page.getByTestId("arch-panel-doc-state").textContent())?.trim()).toBe("out of date");

    await tile("x-svc-stripe").click();
    await page.waitForURL(server.url("/repo/ledger/architecture/x-svc-stripe"));
    expect(await page.getByTestId("arch-panel-port-owner").allTextContents()).toEqual(["payments", "API service"]);
    expect(await page.getByTestId("arch-panel-port").textContent()).toContain("Declared ports: payments and API service. Calls from anywhere else skip them.");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("labels an outside system by the name the extractor gave it", async () => {
    const systems = [{ id: "x-svc-postgres", name: "Postgres (ledger)" }, { id: "x-svc-stripe", name: "Stripe" }];
    await open({ ...ledgerMap, systems }, {}, "/repo/ledger/architecture/x-svc-postgres");
    await page.getByTestId("arch-part-panel").waitFor();
    expect(await tile("x-svc-postgres").locator(".tile-label").textContent()).toBe("Postgres (ledger)");
    expect(await page.getByTestId("arch-part-panel").locator("h2").textContent()).toBe("Postgres (ledger)");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("marks a tile that makes a rule-breaking call, and tells points up from breaks a rule", async () => {
    await open();
    expect(await tile("mobile").getByTestId("arch-tile-flag").getAttribute("data-flag")).toBe("breaks");
    expect(await tile("web").getByTestId("arch-tile-flag").count()).toBe(0);
    await page.close();

    await open({ ...ledgerLargeMap, layersDeclared: false }, {}, "/repo/ledger/architecture?edge=ledger-store%3Ereporting");
    await page.getByTestId("arch-call-panel").waitFor();
    expect(await page.getByTestId("arch-call-rule").getAttribute("data-rule")).toBe("points");
    expect(await page.getByTestId("arch-call-rule").textContent()).toContain("Points up a layer");
    expect(await page.locator('[data-testid="arch-edge"][data-upward="points"]').count()).toBe(1);
    expect(await tile("ledger-store").getByTestId("arch-tile-flag").getAttribute("data-flag")).toBe("points");
    expect(await page.getByTestId("arch-legend").textContent()).toContain("Points up a layer");
    expect(await page.getByTestId("arch-finding-chip").filter({ hasText: "Points up a layer" }).count()).toBe(1);
    await page.close();

    await open(ledgerLargeMap, {}, "/repo/ledger/architecture?edge=ledger-store%3Ereporting");
    await page.getByTestId("arch-call-panel").waitFor();
    expect(await page.getByTestId("arch-call-rule").getAttribute("data-rule")).toBe("breaks");
    expect(await page.getByTestId("arch-call-rule").textContent()).toContain("Breaks a rule: goes up a layer");
    expect(await page.locator('[data-testid="arch-edge"][data-upward="breaks"]').count()).toBe(1);
    await page.close();

    await open(ledgerLargeMap, {}, "/repo/ledger/architecture?lens=docs");
    await page.getByTestId("arch-docs-panel").waitFor();
    expect(await page.locator('[data-testid="arch-edge"][data-upward="breaks"]').count()).toBe(1);
    expect(await page.getByTestId("arch-legend").textContent()).toContain("Goes up a layer");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("draws a freshness bar on each tile and counts the docs, and refreshes the out-of-date ones", async () => {
    await open(ledgerMap, {}, "/repo/ledger/architecture?lens=docs");
    await page.getByTestId("arch-docs-panel").waitFor();
    expect(await tile("ledger-store").getByTestId("arch-tile-fresh").getAttribute("data-freshness")).toBe("out_of_date");
    expect(await tile("web").getByTestId("arch-tile-fresh").getAttribute("data-freshness")).toBe("none");
    expect(await tile("payments").getByTestId("arch-tile-fresh").getAttribute("data-freshness")).toBe("aging");
    const bar = await tile("web").getByTestId("arch-tile-fresh").evaluate((el) => getComputedStyle(el).stroke);
    expect(bar).not.toBe(await tile("web").locator("rect").first().evaluate((el) => getComputedStyle(el).stroke));
    expect(await tile("x-svc-stripe").getByTestId("arch-tile-fresh").count()).toBe(0);
    const legend = await page.getByTestId("arch-legend").textContent();
    expect(legend).toContain("Skips a declared port");
    const counts = await page.getByTestId("arch-docs-count").evaluateAll((rows) => rows.map((row) => [row.getAttribute("data-state"), row.textContent?.replace(/\s+/g, " ").trim()]));
    expect(counts).toEqual([
      ["current", "current 2"],
      ["aging", "aging 1"],
      ["out_of_date", "out of date 1"],
      ["none", "no doc 3"],
    ]);
    await page.getByTestId("arch-docs-refresh").click();
    await page.waitForFunction(() =>
      (Reflect.get(window, "__fakeBackend") as { requests: { command: string | null }[] }).requests.some((r) => r.command === "refresh_knowledge"),
    );
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("gives a doc whose freshness is unknown its own bar and count, not the no-doc look", async () => {
    const parts = ledgerMap.parts.map((held) => (held.id === "payments" ? { ...held, docFreshness: null } : held));
    await open({ ...ledgerMap, parts }, {}, "/repo/ledger/architecture?lens=docs");
    await page.getByTestId("arch-docs-panel").waitFor();
    const bar = (id: string) => tile(id).getByTestId("arch-tile-fresh");
    expect(await bar("payments").getAttribute("data-freshness")).toBe("unknown");
    expect(await metaRows("payments")).toEqual(["doc unknown"]);
    const stroke = (id: string) => bar(id).evaluate((el) => getComputedStyle(el).stroke);
    expect(await stroke("payments")).not.toBe(await stroke("web"));
    expect(await page.locator('[data-testid="arch-docs-count"][data-state="unknown"]').textContent()).toContain("1");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("seeds the file search from the link's query when the box gets focus", async () => {
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: ledgerOverlay }, files: ledgerFiles } }, "/repo/ledger/architecture?q=refund");
    await page.getByTestId("arch-search").focus();
    await page.locator('[data-testid="arch-search-hit"][data-group="files"]').first().waitFor();
    expect(await page.getByTestId("arch-search-group").allTextContents()).toEqual(["Files"]);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("searches parts, the paths parts cover and files, and goes to a file's part", async () => {
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: { 421: ledgerOverlay }, files: ledgerFiles } });
    await page.keyboard.press("/");
    await page.keyboard.type("refund");
    await page.locator('[data-testid="arch-search-hit"][data-group="files"]').first().waitFor();
    expect(await page.getByTestId("arch-search-group").allTextContents()).toEqual(["Files"]);
    expect(await page.locator('[data-testid="arch-search-hit"][data-group="files"]').allTextContents()).toEqual([
      "src/payments/refund.ts in payments",
      "src/payments/refund-queue.ts in payments",
      "src/api/routes/refunds.ts in API service",
      "src/mobile/refund.ts in Mobile app",
    ]);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await page.waitForURL(server.url("/repo/ledger/architecture/api"));
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture"));

    await page.keyboard.press("/");
    await page.keyboard.type("sdk");
    await page.locator('[data-testid="arch-search-hit"][data-group="paths"]').first().waitFor();
    expect(await page.locator('[data-testid="arch-search-hit"][data-group="paths"]').allTextContents()).toEqual(["src/payments-sdk/*.ts payments"]);
    expect(await tile("payments").getAttribute("class")).toContain("hit");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("selects with the keyboard and finds a part with /", async () => {
    await open();
    await tile("cli").focus();
    await page.keyboard.press("Enter");
    await page.waitForURL(server.url("/repo/ledger/architecture/cli"));

    await page.keyboard.press("/");
    expect(await page.evaluate(() => document.activeElement?.getAttribute("data-testid"))).toBe("arch-search");
    await page.keyboard.type("ledger");
    await page.getByTestId("arch-search-list").waitFor();
    expect(await page.getByTestId("arch-search-group").allTextContents()).toEqual(["Parts", "Paths a part covers"]);
    expect(await page.locator('[data-testid="arch-search-hit"][data-group="parts"]').allTextContents()).toEqual([
      "ledger-core Domain, 140 files",
      "ledger-store Storage, 58 files",
    ]);
    await page.waitForURL((url) => url.searchParams.get("q") === "ledger");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await page.waitForURL(server.url("/repo/ledger/architecture/ledger-store"));
    expect(await page.getByTestId("arch-search-list").count()).toBe(0);
    expect(await page.getByTestId("arch-part-panel").getAttribute("data-part")).toBe("ledger-store");

    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => !location.pathname.includes("/architecture"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("goes full screen, floats the panel beside a selection and closes the selection before full screen on Escape", async () => {
    await open();
    expect(await sidebars()).toBe(1);
    await page.getByTestId("arch-full-enter").click();
    await page.waitForURL(server.url("/repo/ledger/architecture?full=1"));
    expect(await page.getByTestId("repo-home-header").count()).toBe(0);
    expect(await page.getByTestId("repo-page-links").count()).toBe(0);
    expect(await sidebars()).toBe(0);
    expect(await page.getByTestId("arch-full-title").textContent()).toContain("northwind/ledger");
    expect(await page.getByTestId("arch-panel").isVisible()).toBe(false);

    await tile("api").click();
    await page.waitForURL(server.url("/repo/ledger/architecture/api?full=1"));
    const panel = page.getByTestId("arch-panel");
    expect(await panel.isVisible()).toBe(true);
    expect(await panel.getAttribute("data-floating")).toBe("true");
    const shown = await panel.boundingBox();
    const zoom = await page.getByTestId("arch-zoom").boundingBox();
    expect(zoom!.y + zoom!.height).toBeLessThanOrEqual(shown!.y);
    const api = await tile("api").boundingBox();
    expect(api!.x + api!.width).toBeLessThan(shown!.x);

    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture?full=1"));
    expect(await panel.isVisible()).toBe(false);
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    await page.getByTestId("repo-home-header").waitFor();
    expect(await sidebars()).toBe(1);

    await page.keyboard.press("f");
    await page.waitForURL(server.url("/repo/ledger/architecture?full=1"));
    await page.getByTestId("arch-full-exit").click();
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    await page.goBack();
    await page.waitForURL(server.url("/repo/ledger/architecture?full=1"));
    expect(await page.getByTestId("repo-page-links").count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("opens a part's folders with the parts around it as dashed doors, and leaves by a door or Escape", async () => {
    const inside = { "ledger-core": ledgerInside };
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: {}, inside } }, "/repo/ledger/architecture/ledger-core");
    await page.getByTestId("arch-panel-open").click();
    await page.waitForURL(server.url("/repo/ledger/architecture?open=ledger-core"));
    await page.getByTestId("arch-crumbs").waitFor();
    expect(await page.getByTestId("arch-crumbs").textContent()).toContain("All parts › ledger-core");
    const crumbs = (await page.getByTestId("arch-crumbs").boundingBox())!;
    const firstBand = (await page.getByTestId("arch-band").first().locator("rect").boundingBox())!;
    expect(crumbs.y + crumbs.height).toBeLessThanOrEqual(firstBand.y);
    expect(await page.getByTestId("arch-row-label").allTextContents()).toEqual([
      "Called from", "Entry", "Used by the entry", "Deeper inside", "Calls into", "Outside systems",
    ]);
    expect(await page.getByTestId("arch-chips").count()).toBe(0);
    expect(await tile("api").getAttribute("data-door")).toBe("true");
    expect(await metaRows("api")).toEqual(["outside this part"]);
    expect(await tile("api").locator("text.tile-label").textContent()).toBe("API service");
    expect(await metaRows("ledger-core/posting")).toEqual(["38 files"]);
    expect(await page.getByTestId("arch-inside-summary").textContent()).toBe("5 folders and 1 file, by how they import each other");

    await tile("ledger-core/posting").click();
    await page.waitForURL((url) => url.searchParams.get("open") === "ledger-core" && url.pathname.endsWith("ledger-core%2Fposting"));
    const panel = page.getByTestId("arch-part-panel");
    expect(await panel.getAttribute("data-part")).toBe("ledger-core/posting");
    expect(await page.getByTestId("arch-panel-paths").textContent()).toBe("src/ledger-core/posting/**");
    expect(await panel.textContent()).not.toContain("Knowledge doc");
    expect(await page.getByTestId("arch-panel-open").count()).toBe(0);

    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture?open=ledger-core"));
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    await page.getByTestId("arch-chips").waitFor();

    await tile("ledger-core").dblclick();
    await page.waitForURL(server.url("/repo/ledger/architecture?open=ledger-core"));
    await tile("payments").click();
    await page.waitForURL(server.url("/repo/ledger/architecture/payments"));
    expect(await page.getByTestId("arch-part-panel").getAttribute("data-part")).toBe("payments");
    expect(await page.getByTestId("arch-crumbs").count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("flags the rule breaks inside a part, lists them under Findings, and marks one as on purpose", async () => {
    const inside = { "ledger-core": structuredClone(ledgerInside) };
    await open(structuredClone(ledgerMap), { arch: { map: structuredClone(ledgerMap), overlays: {}, inside } }, "/repo/ledger/architecture?open=ledger-core");
    await page.getByTestId("arch-inside-findings").waitFor();
    const call = (from: string, to: string) => page.locator(`[data-testid="arch-call"][data-call-from="${from}"][data-call-to="${to}"] [data-testid="arch-edge"]`);
    expect(await call("ledger-core/journal", "x-svc-postgres").getAttribute("data-bypass")).toBe("true");
    expect(await call("ledger-core/periods", "ledger-core/posting").getAttribute("data-upward")).toBe("points");
    expect(await call("ledger-core/posting", "ledger-core/journal").getAttribute("data-bypass")).toBe("false");
    expect(await tile("ledger-core/journal").getByTestId("arch-tile-flag").getAttribute("data-flag")).toBe("breaks");
    expect(await tile("ledger-core/periods").getByTestId("arch-tile-flag").getAttribute("data-flag")).toBe("points");
    const findings = page.getByTestId("arch-inside-finding");
    expect(await findings.count()).toBe(2);
    expect(await findings.first().textContent()).toContain("journal reaches Postgres without going through ledger-store, its declared port.");
    expect(await findings.nth(1).textContent()).toContain("Points up a layer");
    expect(await findings.nth(1).textContent()).toContain("periods sits deeper inside than posting");
    expect(await page.getByTestId("arch-legend").textContent()).toContain("Skips a declared port");

    await findings.first().getByTestId("arch-finding-show").click();
    await page.waitForURL((url) => url.searchParams.get("edge") === "ledger-core/journal>x-svc-postgres" && url.searchParams.get("open") === "ledger-core");
    expect(await page.getByTestId("arch-call-rule").getAttribute("data-rule")).toBe("bypass");
    await page.getByTestId("arch-call-mark").click();
    await page.getByTestId("arch-call-marked").waitFor();
    const backend = await app.backend();
    expect(backend.sent.find((command) => command.kind === "mark_arch_exception")).toMatchObject({ from: "ledger-core/journal", to: "x-svc-postgres" });
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="arch-edge"][data-bypass="true"]').length === 0);
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture?open=ledger-core"));
    expect(await page.getByTestId("arch-inside-finding").count()).toBe(1);

    await page.getByTestId("arch-inside-finding").getByTestId("arch-finding-show").click();
    await page.waitForURL((url) => url.searchParams.get("edge") === "ledger-core/periods>ledger-core/posting");
    expect(await page.getByTestId("arch-call-rule").getAttribute("data-rule")).toBe("points");
    expect(await page.getByTestId("arch-call-mark").count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("leaves to the whole map from a call's Go to on a door, as a click on the door does", async () => {
    const inside = { "ledger-core": ledgerInside };
    await open(ledgerMap, { arch: { map: ledgerMap, overlays: {}, inside } }, "/repo/ledger/architecture?edge=payments%3Eledger-core%2Fposting&open=ledger-core");
    await page.getByRole("button", { name: "Go to posting" }).waitFor();
    await page.getByRole("button", { name: "Go to payments" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture/payments"));
    expect(await page.getByTestId("arch-crumbs").count()).toBe(0);
    expect(await page.getByTestId("arch-part-panel").getAttribute("data-part")).toBe("payments");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("says when a part's inside is still being read, and goes back to all parts", async () => {
    await open(ledgerMap, {}, "/repo/ledger/architecture?open=payments", "arch-inside-state");
    expect(await page.getByTestId("arch-inside-state").getAttribute("data-state")).toBe("loading");
    await page.getByRole("button", { name: "Back to all parts" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture/payments"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("marks a flagged call as on purpose through the service, and the map stops flagging it", async () => {
    await open(structuredClone(ledgerMap), {}, "/repo/ledger/architecture?edge=mobile%3Ex-svc-stripe");
    const call = page.locator('[data-testid="arch-edge"][data-bypass="true"]');
    expect(await call.count()).toBe(1);
    await page.getByTestId("arch-call-mark").click();
    await page.getByTestId("arch-call-marked").waitFor();
    expect(await sent("mark_arch_exception")).toBe(1);
    const backend = await app.backend();
    expect(backend.sent.find((command) => command.kind === "mark_arch_exception")).toMatchObject({ from: "mobile", to: "x-svc-stripe" });
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="arch-edge"][data-bypass="true"]').length === 0);
    expect(await page.getByTestId("arch-call-mark").count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("hides layers and dims everything a finding does not name, replacing history", async () => {
    await open();
    await page.getByTestId("arch-layer-chip").filter({ hasText: "Front ends" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture?hide=Front+ends"));
    expect(await page.getByTestId("arch-row-label").allTextContents()).toEqual(["Service", "Domain", "Storage", "Outside systems"]);
    expect(await tile("web").count()).toBe(0);

    await page.getByTestId("arch-finding-chip").filter({ hasText: "Skips a port" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture?hide=Front+ends&only=port_bypass"));
    expect(await tile("payments").getAttribute("class")).not.toContain("dim");
    expect(await tile("api").getAttribute("class")).toContain("dim");

    await page.getByTestId("arch-finding-show").first().click();
    await page.waitForURL((url) => url.searchParams.get("edge") === "mobile>x-svc-stripe");
    await page.goBack();
    await page.waitForURL(server.url("/repo/ledger/architecture?hide=Front+ends&only=port_bypass"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("shows a finding chip even with a part selected, replacing the selection in history", async () => {
    await open();
    await tile("api").click();
    await page.waitForURL(server.url("/repo/ledger/architecture/api"));
    await page.getByTestId("arch-finding-chip").filter({ hasText: "Skips a port" }).click();
    await page.waitForURL(server.url("/repo/ledger/architecture?only=port_bypass"));
    await page.getByTestId("arch-overview").waitFor();
    expect(await tile("payments").getAttribute("class")).not.toContain("dim");
    expect(await tile("api").getAttribute("class")).toContain("dim");
    await page.goBack();
    await page.waitForURL(server.url("/repo/ledger/architecture"));
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("dims nothing for a link to a part the map does not have", async () => {
    await open(ledgerMap, {}, "/repo/ledger/architecture/no-such-part");
    await page.getByTestId("arch-overview").waitFor();
    expect(await page.locator('[data-testid="arch-tile"].dim').count()).toBe(0);
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("falls back to the map lens, and to no PR, for what the map does not offer", async () => {
    await open({ ...ledgerMap, prs: [] }, {}, "/repo/ledger/architecture?lens=pr");
    expect(await page.getByRole("button", { name: "Map", exact: true }).getAttribute("aria-pressed")).toBe("true");
    expect(await page.getByTestId("arch-pr-overlay").count()).toBe(0);
    await page.close();

    await open(ledgerMap, {}, "/repo/ledger/architecture?lens=pr&pr=999");
    expect(await page.getByTestId("arch-pr-overlay").inputValue()).toBe("");
    expect(app.errors).toEqual([]);
  }, 60_000);

  it("finds a part in a hidden layer, shows its layer again, and clears the search on Escape", async () => {
    await open(ledgerMap, {}, "/repo/ledger/architecture?hide=Front+ends");
    await page.keyboard.press("/");
    await page.keyboard.type("mobile");
    await page.getByTestId("arch-search-list").waitFor();
    expect(await page.getByTestId("arch-search-hit").first().textContent()).toContain("Front ends, hidden");
    await page.keyboard.press("Enter");
    await page.waitForURL(server.url("/repo/ledger/architecture/mobile"));
    await tile("mobile").waitFor();

    await page.keyboard.press("/");
    await page.keyboard.type("led");
    await page.waitForURL((url) => url.searchParams.get("q") === "led");
    await page.keyboard.press("Escape");
    await page.waitForURL(server.url("/repo/ledger/architecture/mobile"));
    expect(await page.getByTestId("arch-search-list").count()).toBe(0);
    expect(await page.getByTestId("arch-part-panel").getAttribute("data-part")).toBe("mobile");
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

import { describe, expect, it } from "bun:test";
import { changesNothing, fixOf, prChange, releaseChange, ruleOf, staleBehind } from "./archChange";
import { archEdge, ledgerCompare, ledgerMap, ledgerOverlay, ledgerPrOverlay, ledgerTwoUnreferenced, ledgerUpwardBypassGone } from "./archFixture";
import { layoutMap } from "./archLayout";
import { lineKey } from "./archRoute";
import { changeSentence, itemOn, nothingText, stripItems } from "./archStrip";

const pr = prChange(ledgerPrOverlay, ledgerMap);
const release = releaseChange(ledgerCompare, ledgerMap);
const said = (change: typeof pr) =>
  changeSentence(change)
    .map((part) => part.text)
    .join("");

describe("a PR's change", () => {
  it("marks each part once, new before changed before importing", () => {
    expect(pr.marks.get("refund-queue")).toBe("new");
    expect(pr.marks.get("payments")).toBe("changed");
    expect(pr.marks.get("web")).toBe("importing");
    expect(pr.extraParts.map((part) => part.id)).toEqual(["refund-queue"]);
  });

  it("splits the calls it adds into rule breaks, and the calls it removes into fixes", () => {
    expect(pr.breaks.map((held) => [lineKey(held.edge.from, held.edge.to), held.rule, held.port])).toEqual([
      [lineKey("refund-queue", "x-svc-stripe"), "bypass", "payments"],
      [lineKey("ledger-store", "api"), "breaks", null],
    ]);
    expect(pr.fixes.map((held) => held.edge.from)).toEqual(["mobile"]);
    expect(ruleOf(pr, lineKey("ledger-store", "api"))?.rule).toBe("breaks");
    expect(fixOf(pr, lineKey("mobile", "x-svc-stripe"))?.port).toBe("payments");
  });

  it("only points up when the layers are inferred", () => {
    const inferred = prChange(ledgerPrOverlay, { ...ledgerMap, layersDeclared: false });
    expect(inferred.breaks.map((held) => held.rule)).toEqual(["bypass"]);
    expect(inferred.points.map((held) => held.edge.to)).toEqual(["api"]);
    expect(said(inferred)).toContain("It breaks 1 rule and fixes 1.");
  });

  it("says what it adds, removes, changes, breaks and fixes", () => {
    expect(said(pr)).toBe("PR #421 adds 1 part and 4 calls, removes 1 call and changes 2 parts. It breaks 2 rules and fixes 1.");
  });

  it("falls back to the calls the head adds when the base was not read", () => {
    const partial = prChange({ ...ledgerPrOverlay, change: { ...ledgerPrOverlay.change!, error: "The base map was not read: node crashed" } }, ledgerMap);
    expect(partial.partial).toBe("The base map was not read: node crashed");
    expect(partial.newParts).toEqual([]);
    expect(partial.goneCalls).toEqual([]);
    expect(partial.breaks).toHaveLength(2);
  });

  it("lists the strip in the order a reviewer reads it, and each item jumps to what it names", () => {
    const items = stripItems(pr, ledgerMap);
    expect(items.map((item) => `${item.mark} ${item.text}`)).toEqual([
      "! refund-queue → Stripe skips payments",
      "! ledger-store → API service goes up a layer",
      "+ refund-queue",
      "+ API service → refund-queue",
      "+ payments → ledger-store",
      "− Mobile app → Stripe, fixes a skipped port",
      "~ payments and API service",
      "? src/payments/legacy-refunds unreferenced",
    ]);
    expect(items[0].target).toMatchObject({ edge: { from: "refund-queue", to: "x-svc-stripe" } });
    expect(itemOn(items[0], { part: null, edge: { from: "refund-queue", to: "x-svc-stripe" } })).toBe(true);
    expect(itemOn(items[2], { part: "refund-queue", edge: null })).toBe(true);
  });

  it("draws the new part, its calls and the removed call", () => {
    const layout = layoutMap({
      ...ledgerMap,
      parts: [...ledgerMap.parts, ...pr.extraParts],
      addedEdges: pr.newCalls,
      addedBypasses: pr.breaks.filter((held) => held.rule === "bypass").map((held) => held.edge),
      goneEdges: pr.goneCalls,
    });
    const line = (from: string, to: string) => layout.lines.find((held) => held.from === from && held.to === to)!;
    expect(line("refund-queue", "x-svc-stripe")).toMatchObject({ added: true, bypass: true });
    expect(line("ledger-store", "api")).toMatchObject({ added: true, upward: "breaks" });
    expect(line("mobile", "x-svc-stripe")).toMatchObject({ gone: true, bypass: false, added: false });
    expect(line("mobile", "x-svc-stripe").label).toContain(", removed");
  });
});

describe("a change whose lists name one thing twice", () => {
  const keys = (items: { key: string }[]) => items.map((item) => item.key);

  it("gives two unreferenced folders in one part a strip item each, with its own key", () => {
    const items = stripItems(prChange(ledgerTwoUnreferenced, ledgerMap), ledgerMap).filter((item) => item.mark === "?");
    expect(items.map((item) => [item.part, item.text])).toEqual([
      ["payments", "src/payments/legacy-refunds unreferenced"],
      ["payments", "src/payments/old-payouts unreferenced"],
    ]);
    expect(new Set(keys(items)).size).toBe(2);
  });

  it("counts a gone call that was both a port bypass and an upward call as one fix", () => {
    const fixes = releaseChange(ledgerUpwardBypassGone, ledgerMap).fixes;
    expect(fixes.map((held) => [held.edge.from, held.edge.to, held.rule])).toEqual([["ledger-store", "x-svc-stripe", "bypass"]]);
    expect(releaseChange(ledgerUpwardBypassGone, { ...ledgerMap, layersDeclared: false }).fixes).toHaveLength(1);
    expect(releaseChange({ ...ledgerUpwardBypassGone, goneUpward: [archEdge("api", "web", 1, { direction: "up" })] }, ledgerMap).fixes).toHaveLength(2);
  });
});

describe("a PR that changes nothing on the map", () => {
  const quiet = prChange({ ...ledgerOverlay, touched: [], importing: [], newEdges: [], changed: [], unowned: ["docs/setup.md", "README.md"] }, ledgerMap);

  it("names the files no part covers", () => {
    expect(changesNothing(quiet)).toBe(true);
    expect(changesNothing(pr)).toBe(false);
    expect(nothingText(quiet)).toBe("PR #421 changes only files no part covers: docs/setup.md, README.md. Nothing on the map moves.");
    expect(nothingText({ ...quiet, unowned: ["a", "b", "c", "d"], unownedMore: 6 })).toContain("a, b, c, and 7 more");
  });

  it("still changes a part when only its files that are not code change", () => {
    const docsOnly = prChange(
      {
        ...ledgerOverlay,
        touched: ["payments"],
        importing: [],
        newEdges: [],
        newBypasses: [],
        changed: [{ part: "payments", files: 2, paths: ["src/payments/README.md", "src/payments/rates.json"] }],
        unowned: [],
      },
      ledgerMap,
    );
    expect(changesNothing(docsOnly)).toBe(false);
    expect(said(docsOnly)).toBe("PR #421 changes 1 part.");
  });
});

describe("a release's change", () => {
  it("keeps the gone part as a ghost in its old layer", () => {
    expect(release.marks.get("batch")).toBe("gone");
    expect(release.extraParts.map((part) => [part.id, part.layer])).toEqual([["batch", "Service"]]);
    expect(release.marks.get("payments")).toBe("moved");
  });

  it("says what is new and gone since the release, and the new rule breaks", () => {
    expect(said(release)).toBe("Since release/v1.0.0: 1 part new, 1 gone, 1 moved layer, 1 call new, 1 call gone. 1 new rule break.");
    expect(stripItems(release, ledgerMap).map((item) => item.mark)).toEqual(["!", "+", "−", "↓", "+", "−"]);
  });
});

describe("the stale map", () => {
  it("counts only when the overlay was read against the map that is shown", () => {
    expect(staleBehind({ ...ledgerOverlay, mapBehind: 3 }, ledgerMap)).toBe(3);
    expect(staleBehind({ ...ledgerOverlay, mapBehind: 0 }, ledgerMap)).toBeNull();
    expect(staleBehind({ ...ledgerOverlay, mapBehind: 3 }, { commit: "aaaaaaa" })).toBeNull();
    expect(staleBehind(null, ledgerMap)).toBeNull();
  });
});

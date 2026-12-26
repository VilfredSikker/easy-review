import { describe, expect, it } from "bun:test";
import { knowledge, knowledgeRow } from "./knowledgeFixture";
import {
  byText,
  changeText,
  filterChips,
  lineDiff,
  parseDocFilter,
  parseRoutes,
  pendingFor,
  pendingSource,
  proposedDocs,
  selectedDoc,
  shownDocs,
  stampText,
  writtenByLine,
} from "./knowledgeModel";

const docs = knowledge().docs;

describe("doc filters", () => {
  it("counts every filter, and reads an unknown query as All", () => {
    expect(filterChips(docs).map((chip) => `${chip.label} ${chip.count}`)).toEqual([
      "All 3",
      "Out of date 1",
      "Aging 1",
      "Current 1",
    ]);
    expect(parseDocFilter("aging")).toBe("aging");
    expect(parseDocFilter("stale")).toBe("all");
    expect(parseDocFilter(undefined)).toBe("all");
  });

  it("lists an unknown doc under All only", () => {
    const rows = [knowledgeRow({ freshness: "unknown" })];
    expect(shownDocs(rows, "all")).toHaveLength(1);
    expect(shownDocs(rows, "current")).toEqual([]);
  });

  it("selects the doc the URL names, else the first shown", () => {
    expect(selectedDoc(docs, "payments")?.id).toBe("payments");
    expect(selectedDoc(docs, "gone")?.id).toBe("storage-layer");
    expect(selectedDoc([], undefined)).toBeNull();
  });
});

describe("doc lines", () => {
  it("says how much changed, how many files are new, and why it is unknown", () => {
    expect(changeText(knowledgeRow())).toBe("41% changed, 1 new file");
    expect(changeText(knowledgeRow({ approximate: true, newFiles: [] }))).toBe("about 41% changed");
    expect(changeText(knowledgeRow({ changedPct: 0, newFiles: [] }))).toBe("");
    expect(changeText(knowledgeRow({ freshness: "unknown", unknownReason: "commit missing" }))).toBe("commit missing");
  });

  it("names the stamp, its age and who wrote it", () => {
    expect(stampText(knowledgeRow())).toBe("9c1e0d2 · 1w ago");
    expect(stampText(knowledgeRow({ commit: null, checkedAt: null }))).toBe("Never checked");
    expect(byText(knowledgeRow({ source: "agent", edited: true }))).toBe("Agent, edited");
    expect(byText(knowledgeRow({ source: "user", edited: true }))).toBe("You");
    expect(writtenByLine(knowledgeRow({ edited: true }))).toBe("Written by Setup, edited since");
  });

  it("reads one route per line", () => {
    expect(parseRoutes(" src/** \n\n api/billing.ts\n")).toEqual(["src/**", "api/billing.ts"]);
  });
});

describe("pending changes", () => {
  const item = {
    id: "p1",
    docId: "payments",
    kind: "content" as const,
    body: "new",
    reason: "",
    pr: 419,
    run: null,
    fromContributor: true,
    createdAt: "2026-12-01T00:00:00Z",
  };

  it("splits a doc's changes from proposed docs and names their source", () => {
    const held = knowledge({ pending: [item, { ...item, id: "p2", docId: null, kind: "new_doc" }] });
    expect(pendingFor(held, "payments").map((p) => p.id)).toEqual(["p1"]);
    expect(proposedDocs(held).map((p) => p.id)).toEqual(["p2"]);
    expect(pendingSource(item)).toBe("A review on PR #419 (a contributor's PR)");
    expect(pendingSource({ pr: null, fromContributor: false })).toBe("A review");
  });

  it("marks the lines a proposal removes and adds", () => {
    expect(lineDiff("a\nledger_entries_v1\nc\n", "a\nledger_entries\nc\nd").map((line) => `${line.kind}:${line.text}`)).toEqual([
      "same:a",
      "del:ledger_entries_v1",
      "add:ledger_entries",
      "same:c",
      "add:d",
    ]);
    expect(lineDiff("", "a")).toEqual([{ kind: "add", text: "a" }]);
  });
});

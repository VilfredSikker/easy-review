import { describe, expect, it } from "bun:test";
import type { ActivityRow } from "$lib/protocol/generated/ActivityRow";
import {
  areaCounts,
  changeText,
  filterRows,
  groupByDay,
  latestRun,
  setupRunView,
  triggerCounts,
  triggerText,
} from "./activityModel";

function row(id: string, over: Partial<ActivityRow> = {}): ActivityRow {
  return {
    id,
    at: new Date(2026, 11, 26, 10, 0).toISOString(),
    area: "memory",
    change: { kind: "memory_added", subjects: ["m1"] },
    trigger: { kind: "user", action: "add_memory" },
    result: "applied",
    canUndo: false,
    ...over,
  };
}

const setup = { kind: "setup_run", run: "run-1" } as const;
const written = row("w", {
  area: "setup",
  change: { kind: "setup_written", subjects: ["memory", "repo_profile", "risk_rules", "arch_map"] },
  trigger: setup,
  canUndo: true,
});

describe("day grouping", () => {
  it("splits at local midnight, not UTC midnight", () => {
    const before = process.env.TZ;
    process.env.TZ = "America/Los_Angeles";
    try {
      const at = (day: number, hour: number, minute: number) => new Date(2026, 11, day, hour, minute).toISOString();
      const rows = [
        row("a", { at: at(26, 0, 1) }),
        row("b", { at: at(25, 23, 59) }),
        row("c", { at: at(25, 0, 0) }),
        row("d", { at: at(20, 12, 0) }),
      ];
      expect(new Date(rows[1].at).getUTCDate()).toBe(26);
      const groups = groupByDay(rows, new Date(2026, 11, 26, 9, 0));
      expect(groups.map((group) => [group.label, group.rows.map((r) => r.id)])).toEqual([
        ["Today", ["a"]],
        ["Yesterday", ["b", "c"]],
        [expect.stringMatching(/^Sun,? 20 Dec$/), ["d"]],
      ]);
    } finally {
      if (before === undefined) delete process.env.TZ;
      else process.env.TZ = before;
    }
  });
});

describe("filters", () => {
  const rows = [
    row("u"),
    row("r", { trigger: { kind: "review_run", run: "x", pr: 7, flow: "deep" } }),
    row("w", { area: "map", trigger: { kind: "watcher", reason: "head_moved" } }),
    row("m", { area: "map", trigger: { kind: "mcp", tool: "memory_add" } }),
    row("e", { area: "map", trigger: { kind: "map_extract", commit: "4f2c9a1d8e" } }),
    written,
  ];

  it("puts watcher, map and MCP under Automatic", () => {
    expect(filterRows(rows, "automatic", "everything").map((r) => r.id)).toEqual(["w", "m", "e"]);
    expect(filterRows(rows, "reviews", "everything").map((r) => r.id)).toEqual(["r"]);
    expect(filterRows(rows, "all", "map").map((r) => r.id)).toEqual(["w", "m", "e"]);
    expect(filterRows(rows, "you", "setup")).toEqual([]);
  });

  it("counts from the whole journal, not the page", () => {
    const activity = {
      repo: "northwind/ledger",
      entries: [],
      damaged: false,
      hasOlder: true,
      byArea: [{ area: "map" as const, entries: 4 }, { area: "memory" as const, entries: 2 }],
      byTrigger: [{ trigger: "watcher" as const, entries: 3 }, { trigger: "mcp" as const, entries: 2 }],
    };
    expect(triggerCounts(activity).automatic).toBe(5);
    expect(areaCounts(activity).everything).toBe(6);
  });

  it("words changes and triggers", () => {
    expect(changeText(written)).toEqual({ title: "Setup ran", detail: "Memory, Repo profile, Risk rules, Architecture map" });
    expect(changeText(row("x", { change: { kind: "map_imported", subjects: ["warnings:2"] } })).detail).toBe("2 warnings");
    expect(triggerText({ kind: "review_run", run: "x", pr: 421, flow: "deep" })).toBe("Deep review · PR #421");
    expect(triggerText({ kind: "watcher", reason: "head_moved" })).toBe("Watcher · head moved");
  });
});

describe("setup run", () => {
  it("lists what undo will skip from the changes recorded after the run", () => {
    const rows = [
      row("later-rules", { area: "setup", change: { kind: "risk_rules_written", subjects: ["risk_rules"] } }),
      row("later-memory", { change: { kind: "memory_edited", subjects: ["m1"] } }),
      written,
      row("earlier", { area: "setup", change: { kind: "risk_rules_written", subjects: ["risk_rules"] } }),
    ];
    const view = setupRunView(rows, "run-1");
    expect(view?.skipped).toEqual([
      { label: "Memory", reason: "the ones changed since this run are kept" },
      { label: "Risk rules", reason: "changed since this run" },
      { label: "Architecture map", reason: "undo never changes the map" },
    ]);
    expect(view?.restores).toEqual(["Memory", "Repo profile"]);
  });

  it("ignores waiting and rejected proposals", () => {
    const view = setupRunView([row("p", { result: "waiting" }), written], "run-1");
    expect(view?.skipped.map((area) => area.label)).toEqual(["Architecture map"]);
  });

  it("shows what an undo put back and what it kept", () => {
    const undo = row("z", {
      area: "setup",
      change: { kind: "setup_undone", subjects: ["repo_profile"] },
      trigger: setup,
      result: "undone",
    });
    const view = setupRunView([undo, { ...written, canUndo: false }], "run-1");
    expect(view?.undone).toBe(true);
    expect(view?.areas.map((area) => [area.label, area.state]).slice(0, 2)).toEqual([["Memory", "kept"], ["Repo profile", "restored"]]);
    expect(latestRun([undo, written])).toBe("run-1");
  });

  it("claims neither kept nor put back after an undo that can be retried", () => {
    const undo = row("z", {
      area: "setup",
      change: { kind: "setup_undone", subjects: ["memory"] },
      trigger: setup,
      result: "undone",
    });
    const view = setupRunView([undo, written], "run-1");
    expect(view?.areas.map((area) => area.state)).toEqual(["restored_unchanged", "not_restored", "not_restored", "kept"]);
  });
});

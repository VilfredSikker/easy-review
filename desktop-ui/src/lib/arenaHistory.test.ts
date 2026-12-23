import { describe, expect, it } from "bun:test";
import { captureHistoryFlowOrigin, openArenaHistory } from "./arenaHistory";
import { arenaAcceptanceRoute } from "./arenaFlowAcceptance";
import type { ErError } from "./protocol/generated/ErError";
import type { ReviewFlowRecord } from "./pageTypes";
import type { ArenaRunView } from "./types/arena";

function snapshot(kind: "models" | "review_flow" | "seeded"): ArenaRunView {
  return {
    run: { id: "deep-a", status: "complete", config: { run_kind: kind }, reviewers: [{}, {}] },
  } as ArenaRunView;
}

function rejectedWith(kind: ErError["kind"], message: string): Promise<never> {
  const rejected = Promise.withResolvers<never>();
  rejected.reject({ kind, message } satisfies ErError);
  return rejected.promise;
}

function capturedFlow(depth: ReviewFlowRecord["depth"]) {
  return captureHistoryFlowOrigin({
    review_bucket_er_dir: "/a/branch",
    review_flow: { depth, arena_run_id: "deep-a" } as ReviewFlowRecord,
  });
}

describe("opening Arena history", () => {
  it("captures only Deep flow ownership from the visible bucket", () => {
    expect(capturedFlow("deep")).toEqual({ erDir: "/a/branch", runId: "deep-a" });
    expect(captureHistoryFlowOrigin(null)).toBeNull();
  });

  it("keeps Quick and Standard seeded history on the verification path", async () => {
    for (const depth of ["quick", "standard"] as const) {
      const origin = capturedFlow(depth);
      expect(origin).toBeNull();
      const calls: string[] = [];
      const opened = await openArenaHistory("deep-a", origin, "/a/branch", {
        loadArena: async () => { calls.push("arena_get"); return snapshot("seeded"); },
        loadFlow: async () => { throw new Error("Seeded verification is not a Deep result"); },
      });
      expect(calls).toEqual(["arena_get"]);
      expect(opened.snapshot.run.config.run_kind).toBe("seeded");
      expect(opened.flowOrigin).toBeNull();
    }
  });
  it("restores the captured bucket before accepting a current Deep result", async () => {
    const calls: string[] = [];
    const opened = await openArenaHistory("deep-a", capturedFlow("deep"), "/a/branch", {
      loadArena: async () => { calls.push("arena_get"); return snapshot("review_flow"); },
      loadFlow: async (origin) => { calls.push(`flow_get_run:${origin.erDir}:${origin.runId}`); return snapshot("review_flow"); },
    });
    expect(calls).toEqual(["flow_get_run:/a/branch:deep-a"]);
    expect(arenaAcceptanceRoute(opened.flowOrigin, "deep-a", ["f1"], opened.snapshot.run.config.run_kind)).toEqual({
      kind: "flow", erDir: "/a/branch", runId: "deep-a", findingIds: ["f1"],
    });
  });

  it("accepts a former Deep run whose view the service still knows", async () => {
    for (const current of [{ erDir: "/a/branch", runId: "deep-b" }, null]) {
      const calls: string[] = [];
      const opened = await openArenaHistory("deep-a", current, "/a/branch", {
        loadArena: async () => snapshot("review_flow"),
        loadFlow: async (origin) => { calls.push(`${origin.erDir}:${origin.runId}`); return snapshot("review_flow"); },
      });
      expect(calls).toEqual(["/a/branch:deep-a"]);
      expect(arenaAcceptanceRoute(opened.flowOrigin, "deep-a", ["f1"], opened.snapshot.run.config.run_kind)).toEqual({
        kind: "flow", erDir: "/a/branch", runId: "deep-a", findingIds: ["f1"],
      });
    }
  });

  it("keeps a former Deep run read only when its view is unknown", async () => {
    const readers = {
      loadArena: async () => snapshot("review_flow"),
      loadFlow: () => rejectedWith("refused", "Unknown or stale review-flow run"),
    };
    for (const bucket of ["/a/branch", null]) {
      const opened = await openArenaHistory("deep-a", null, bucket, readers);
      expect(opened.snapshot.run.id).toBe("deep-a");
      expect(opened.flowOrigin).toBeNull();
      expect(() => arenaAcceptanceRoute(opened.flowOrigin, "deep-a", ["f1"], opened.snapshot.run.config.run_kind)).toThrow("Start a new Review");
    }
  });

  it("does not call a Deep run unknown after a passing failure", async () => {
    const opened = openArenaHistory("deep-a", null, "/a/branch", {
      loadArena: async () => snapshot("review_flow"),
      loadFlow: () => rejectedWith("internal", "timed out"),
    });
    await expect(opened).rejects.toEqual({ kind: "internal", message: "timed out" });
  });

  it("keeps manual history on the manual acceptance command", async () => {
    const opened = await openArenaHistory("deep-a", null, "/a/branch", {
      loadArena: async () => snapshot("models"),
      loadFlow: async () => { throw new Error("manual run has no flow"); },
    });
    expect(arenaAcceptanceRoute(opened.flowOrigin, "deep-a", ["f1"], opened.snapshot.run.config.run_kind).kind).toBe("manual");
  });
});

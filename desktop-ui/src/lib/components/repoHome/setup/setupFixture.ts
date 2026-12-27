import type { RepoSetupSettings } from "$lib/protocol/generated/RepoSetupSettings";
import type { SetupRunSummary } from "$lib/protocol/generated/SetupRunSummary";

export function settings(over: Partial<RepoSetupSettings> = {}): RepoSetupSettings {
  return {
    staleThresholdPct: 30,
    suggestOnInstructionFiles: true,
    suggestOnOutOfDateDocs: true,
    suggestOnFlaggedDocs: true,
    ...over,
  };
}

export function lastRun(): SetupRunSummary {
  const step = { agent: null, note: null, action: null };
  return {
    runId: "setup-1",
    entryId: "a1",
    at: "2026-12-25T17:30:00Z",
    result: "applied",
    wrote: ["memory", "profile", "risk_rules"],
    steps: [
      { ...step, step: "read_repo", wrote: [], tookMs: 8000, result: "done" },
      { ...step, step: "digest_instructions", agent: "claude", wrote: [], tookMs: 110_000, result: "done" },
      {
        ...step,
        step: "extract_map",
        wrote: [],
        tookMs: 600,
        result: "skipped",
        note: "needs Node 18+ or Bun",
        action: "Import a map",
      },
    ],
  };
}

import type { Knowledge } from "$lib/protocol/generated/Knowledge";
import type { KnowledgeRow } from "$lib/protocol/generated/KnowledgeRow";

export function knowledgeRow(over: Partial<KnowledgeRow> = {}): KnowledgeRow {
  return {
    id: "storage-layer",
    title: "Storage layer",
    body: "## What it covers\n\nledger-store owns every write.\n\n## Tables\n\nledger_entries_v1, accounts.",
    routes: ["crates/ledger-store/**"],
    part: "ledger-store",
    commit: "9c1e0d2aa1",
    checkedAt: new Date(Date.now() - 12 * 86_400_000).toISOString(),
    source: "setup",
    edited: false,
    followsPart: false,
    freshness: "out_of_date",
    changedPct: 41,
    approximate: false,
    unknownReason: null,
    newFiles: ["crates/ledger-store/migrations/0009.sql"],
    mostChanged: [{ path: "crates/ledger-store/src/entries.rs", lines: 210 }],
    lastFlag: null,
    commitsSince: null,
    ...over,
  };
}

export function knowledge(over: Partial<Knowledge> = {}): Knowledge {
  return {
    repo: "northwind/ledger",
    docs: [
      knowledgeRow(),
      knowledgeRow({
        id: "payments",
        title: "Payments flow",
        routes: ["src/payments/**", "api/billing.ts"],
        part: "payments",
        source: "user",
        freshness: "aging",
        changedPct: 18,
        newFiles: [],
        mostChanged: [],
      }),
      knowledgeRow({
        id: "api",
        title: "API conventions",
        routes: ["services/api/**"],
        part: "API service",
        source: "agent",
        edited: true,
        freshness: "current",
        changedPct: 7,
        newFiles: [],
        mostChanged: [],
      }),
    ],
    pending: [],
    staleThresholdPct: 30,
    head: "4f2c9a1d8e",
    damaged: false,
    ...over,
  };
}

import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";

const part = (id: string, label: string, layer: string, files: number, doc: Pick<ArchPart, "docId" | "docFreshness"> | null = null): ArchPart => ({
  id,
  label,
  layer,
  files,
  docId: doc?.docId ?? null,
  docFreshness: doc?.docFreshness ?? null,
});

export const LEDGER_ROOT = "/work/northwind/ledger";

export const ledgerCompare: ArchCompare = {
  otherRef: "release/v1.0.0",
  otherCommit: "9b1e7d02c4",
  commit: "4f2c9a1d8e",
  extracting: false,
  error: null,
  partsAdded: ["mobile"],
  partsRemoved: ["batch"],
  layerMoves: [{ part: "payments", from: "Service", to: "Domain" }],
  newEdges: [{ from: "mobile", to: "api", references: 6 }],
  goneEdges: [{ from: "batch", to: "ledger-core", references: 4 }],
  newBypasses: [{ from: "mobile", to: "x-svc-stripe", references: 2 }],
  goneBypasses: [],
};

export const ledgerMap: ArchMap = {
  repo: "northwind/ledger",
  root: LEDGER_ROOT,
  commit: "4f2c9a1d8e",
  runtime: "node",
  extracting: false,
  error: null,
  parts: [
    part("web", "Web app", "Front ends", 312),
    part("cli", "CLI", "Front ends", 48),
    part("mobile", "Mobile app", "Front ends", 204),
    part("api", "API service", "Service", 96, { docId: "api-service", docFreshness: "current" }),
    part("ledger-core", "ledger-core", "Domain", 140, { docId: "ledger-core", docFreshness: "current" }),
    part("payments", "payments", "Domain", 77, { docId: "payments", docFreshness: "aging" }),
    part("ledger-store", "ledger-store", "Storage", 58, { docId: "ledger-store", docFreshness: "out_of_date" }),
  ],
  edges: [
    { from: "web", to: "api", references: 40 },
    { from: "cli", to: "api", references: 12 },
    { from: "mobile", to: "api", references: 31 },
    { from: "mobile", to: "x-svc-stripe", references: 2 },
    { from: "api", to: "ledger-core", references: 22 },
    { from: "api", to: "payments", references: 9 },
    { from: "ledger-core", to: "ledger-store", references: 18 },
    { from: "payments", to: "x-svc-stripe", references: 7 },
    { from: "ledger-store", to: "x-svc-postgres", references: 11 },
  ],
  findings: [
    {
      kind: "port_bypass",
      summary: "Reaches x-svc-stripe without going through payments",
      parts: ["mobile", "payments"],
      paths: ["src/mobile/checkout.ts", "src/mobile/refund.ts"],
      checkFirst: false,
    },
    { kind: "layering", summary: "The layers hold: of 152 references, 0% go up and 4% sideways", parts: [], paths: [], checkFirst: false },
    {
      kind: "central_part",
      summary: "Reaches 4 of 6 other parts and starts 30% of the references",
      parts: ["api"],
      paths: [],
      checkFirst: false,
    },
    {
      kind: "unreferenced_folder",
      summary: "Nothing seems to reach src/ledger-store/legacy; check before deleting it",
      parts: ["ledger-store"],
      paths: ["src/ledger-store/legacy/a.ts", "src/ledger-store/legacy/b.ts", "src/ledger-store/legacy/c.ts"],
      checkFirst: true,
    },
  ],
  prs: [
    { number: 421, title: "Settle refunds through payments", available: true },
    { number: 433, title: "Batch export for auditors", available: false },
  ],
  release: "release/v1.0.0",
  compare: null,
};

export const ledgerOverlay: ArchOverlay = {
  repo: "northwind/ledger",
  root: LEDGER_ROOT,
  pr: 421,
  available: true,
  unavailableReason: null,
  extracting: false,
  error: null,
  head: "c0ffee1234",
  mergeBase: "4f2c9a1d8e",
  touched: ["payments", "api"],
  importing: ["web", "cli", "mobile"],
  newEdges: [{ from: "payments", to: "ledger-store", references: 3 }],
  newBypasses: [],
};

import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";

const LAYERS = ["Front ends", "Service", "Domain", "Storage"];

type PartExtra = Partial<Pick<ArchPart, "paths" | "docId" | "docFreshness" | "docCommitsSince">>;

const part = (id: string, label: string, layer: string, files: number, over: PartExtra = {}): ArchPart => ({
  id,
  label,
  layer,
  rank: Math.max(0, LAYERS.indexOf(layer)),
  files,
  paths: [`src/${id}/**`],
  docId: null,
  docFreshness: null,
  docCommitsSince: null,
  ...over,
});

export const archEdge = (from: string, to: string, references: number, over: Partial<ArchEdge> = {}): ArchEdge => ({
  from,
  to,
  references,
  direction: "down",
  allowed: false,
  sites: [],
  ...over,
});

export const archFinding = (over: Partial<ArchFinding> & Pick<ArchFinding, "kind" | "summary">): ArchFinding => ({
  parts: [],
  paths: [],
  checkFirst: false,
  edge: null,
  port: null,
  declared: false,
  ...over,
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
  newEdges: [archEdge("mobile", "api", 6)],
  goneEdges: [archEdge("batch", "ledger-core", 4)],
  newBypasses: [archEdge("mobile", "x-svc-stripe", 2)],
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
    part("api", "API service", "Service", 96, { docId: "api-service", docFreshness: "current", docCommitsSince: 2 }),
    part("ledger-core", "ledger-core", "Domain", 140, { docId: "ledger-core", docFreshness: "current", docCommitsSince: 0 }),
    part("payments", "payments", "Domain", 77, {
      paths: ["src/payments/**", "src/payments-sdk/*.ts"],
      docId: "payments",
      docFreshness: "aging",
      docCommitsSince: 9,
    }),
    part("ledger-store", "ledger-store", "Storage", 58, { docId: "ledger-store", docFreshness: "out_of_date", docCommitsSince: 31 }),
  ],
  edges: [
    archEdge("web", "api", 40),
    archEdge("cli", "api", 12),
    archEdge("mobile", "api", 31),
    archEdge("mobile", "x-svc-stripe", 2, {
      direction: "skip",
      sites: [
        { path: "src/mobile/checkout.ts", line: 42 },
        { path: "src/mobile/refund.ts", line: 17 },
      ],
    }),
    archEdge("api", "ledger-core", 22),
    archEdge("api", "payments", 9),
    archEdge("ledger-core", "ledger-store", 18),
    archEdge("payments", "x-svc-stripe", 7, { direction: "skip" }),
    archEdge("ledger-store", "x-svc-postgres", 11),
  ],
  findings: [
    archFinding({
      kind: "port_bypass",
      summary: "Reaches x-svc-stripe without going through payments",
      parts: ["mobile", "payments"],
      paths: ["src/mobile/checkout.ts", "src/mobile/refund.ts"],
      edge: { from: "mobile", to: "x-svc-stripe" },
      port: "payments",
      declared: true,
    }),
    archFinding({ kind: "layering", summary: "The layers hold: of 152 references, 0% go up and 4% sideways", declared: true }),
    archFinding({ kind: "central_part", summary: "Reaches 4 of 6 other parts and starts 30% of the references", parts: ["api"] }),
    archFinding({
      kind: "unreferenced_folder",
      summary: "Nothing seems to reach src/ledger-store/legacy; check before deleting it",
      parts: ["ledger-store"],
      paths: ["src/ledger-store/legacy/a.ts", "src/ledger-store/legacy/b.ts", "src/ledger-store/legacy/c.ts"],
      checkFirst: true,
    }),
  ],
  prs: [
    { number: 421, title: "Settle refunds through payments", available: true },
    { number: 433, title: "Batch export for auditors", available: false },
  ],
  release: "release/v1.0.0",
  compare: null,
  layersDeclared: true,
  ports: [
    { system: "x-svc-stripe", part: "payments" },
    { system: "x-svc-postgres", part: "ledger-store" },
  ],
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
  newEdges: [archEdge("payments", "ledger-store", 3)],
  newBypasses: [],
};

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

const LARGE_LAYERS = ["Front ends", "Edge", "Service", "Domain", "Storage"];
const largeParts: [string, number][][] = [
  [["web", 312], ["admin", 188], ["mobile", 204], ["cli", 48], ["partner", 96], ["docs-site", 40]],
  [["public-api", 96], ["admin-api", 58], ["webhooks-in", 22], ["graphql", 64], ["jobs", 37]],
  [["accounts", 61], ["invoicing", 88], ["payments", 77], ["refunds", 29], ["reconciliation", 44], ["reporting", 52], ["notifications", 31], ["auth", 40], ["fx-rates", 12], ["audit-log", 18], ["search", 26]],
  [["ledger-core", 140], ["money", 22], ["tax-rules", 35], ["schedules", 19], ["policies", 14], ["statements", 27]],
  [["ledger-store", 58], ["event-bus", 21], ["cache", 9], ["blob-store", 11], ["search-index", 14], ["config", 8]],
];
const largeEdges = `web>public-api:40 web>graphql:22 admin>admin-api:31 mobile>public-api:28 mobile>graphql:9 cli>public-api:12 partner>public-api:14
  partner>auth:3 docs-site>config:2 public-api>accounts:18 public-api>invoicing:16 public-api>payments:20 public-api>auth:12 public-api>search:6
  admin-api>accounts:9 admin-api>reporting:11 admin-api>audit-log:7 admin-api>auth:8 admin-api>refunds:5 webhooks-in>payments:10
  webhooks-in>reconciliation:6 graphql>accounts:8 graphql>invoicing:7 graphql>reporting:4 jobs>reconciliation:9 jobs>statements:5
  jobs>notifications:4 jobs>fx-rates:3 accounts>ledger-core:14 accounts>policies:4 invoicing>ledger-core:9 invoicing>tax-rules:8
  invoicing>money:6 invoicing>schedules:5 payments>ledger-core:11 payments>money:7 payments>x-svc-stripe:9 refunds>payments:6
  refunds>ledger-core:4 reconciliation>ledger-core:8 reconciliation>x-svc-stripe:3 reporting>statements:7 reporting>ledger-store:5
  notifications>x-svc-ses:6 notifications>event-bus:4 auth>cache:5 auth>config:3 fx-rates>x-net:4 fx-rates>money:3 audit-log>event-bus:6
  search>search-index:7 invoicing>notifications:3 payments>notifications:2 ledger-core>ledger-store:16 ledger-core>money:10
  ledger-core>event-bus:5 tax-rules>money:4 schedules>ledger-core:3 statements>ledger-core:6 statements>blob-store:3 policies>config:2
  ledger-store>x-svc-postgres:12 event-bus>x-svc-redis:5 cache>x-svc-redis:6 blob-store>x-svc-s3:4 search-index>x-svc-opensearch:5
  ledger-store>reporting:1`;

export const ledgerLargeMap: ArchMap = {
  ...ledgerMap,
  parts: largeParts.flatMap((layer, at) => layer.map(([id, files]) => part(id, id, LARGE_LAYERS[at], files))),
  edges: largeEdges
    .trim()
    .split(/\s+/)
    .map((token) => {
      const [pair, references] = token.split(":");
      const [from, to] = pair.split(">");
      return { from, to, references: Number(references) };
    }),
  findings: [],
  prs: [],
  release: null,
};

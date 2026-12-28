import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchFileHit } from "$lib/protocol/generated/ArchFileHit";
import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { ArchInside } from "$lib/protocol/generated/ArchInside";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";

const LAYERS = ["Front ends", "Service", "Domain", "Storage"];

type PartExtra = Partial<Pick<ArchPart, "rank" | "paths" | "docId" | "docFreshness" | "docCommitsSince">>;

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
  newParts: [part("mobile", "Mobile app", "Front ends", 204)],
  goneParts: [part("batch", "batch", "Service", 23, { paths: ["src/batch/**"] })],
  newUpward: [],
  goneUpward: [],
  newSideways: [],
  newUnreferenced: [],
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
    archFinding({ kind: "layering", summary: "The layers hold: of 152 references, none go up a layer and 4% go sideways", declared: true }),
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
  systems: [
    { id: "x-svc-postgres", name: "Postgres" },
    { id: "x-svc-stripe", name: "Stripe" },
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
  change: null,
  changed: [
    { part: "payments", files: 6, paths: ["src/payments/refund.ts", "src/payments/settle.ts"] },
    { part: "api", files: 3, paths: ["src/api/refunds.ts"] },
  ],
  unowned: [],
  unownedMore: 0,
  mapCommit: "4f2c9a1d8e",
  mapBehind: 0,
};

const refundQueue = part("refund-queue", "refund-queue", "Service", 9, { paths: ["src/refund-queue/**"] });
const prEdges = [
  archEdge("api", "refund-queue", 4),
  archEdge("refund-queue", "x-svc-stripe", 3, { direction: "skip", sites: [{ path: "src/refund-queue/charge.ts", line: 12 }] }),
  archEdge("ledger-store", "api", 2, { direction: "up", sites: [{ path: "src/ledger-store/notify.ts", line: 30 }] }),
  archEdge("payments", "ledger-store", 3),
];

export const ledgerPrOverlay: ArchOverlay = {
  ...ledgerOverlay,
  touched: ["payments", "api", "refund-queue"],
  newEdges: prEdges,
  newBypasses: [prEdges[1]],
  change: {
    otherRef: "merge base",
    otherCommit: "4f2c9a1d8e",
    commit: "c0ffee1234",
    extracting: false,
    error: null,
    partsAdded: ["refund-queue"],
    partsRemoved: [],
    layerMoves: [],
    newEdges: prEdges,
    goneEdges: [archEdge("mobile", "x-svc-stripe", 2, { direction: "skip" })],
    newBypasses: [prEdges[1]],
    goneBypasses: [archEdge("mobile", "x-svc-stripe", 2, { direction: "skip" })],
    newParts: [refundQueue],
    goneParts: [],
    newUpward: [prEdges[2]],
    goneUpward: [],
    newSideways: [],
    newUnreferenced: [
      archFinding({
        kind: "unreferenced_folder",
        summary: "Nothing seems to reach src/payments/legacy-refunds; check before deleting it",
        parts: ["payments"],
        paths: ["src/payments/legacy-refunds/a.ts", "src/payments/legacy-refunds/b.ts"],
        checkFirst: true,
      }),
    ],
  },
  changed: [...ledgerOverlay.changed, { part: "refund-queue", files: 9, paths: ["src/refund-queue/charge.ts"] }],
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

const UPWARD_LARGE: Readonly<Record<string, Partial<ArchEdge>>> = {
  "ledger-store>reporting": { direction: "up", sites: [{ path: "src/ledger-store/report-hooks.ts", line: 8 }] },
};

export const ledgerFiles: ArchFileHit[] = [
  { path: "src/payments/refund.ts", part: "payments" },
  { path: "src/payments/refund-queue.ts", part: "payments" },
  { path: "src/api/routes/refunds.ts", part: "api" },
  { path: "src/mobile/refund.ts", part: "mobile" },
];

export const ledgerLargeMap: ArchMap = {
  ...ledgerMap,
  parts: largeParts.flatMap((layer, at) => layer.map(([id, files]) => part(id, id, LARGE_LAYERS[at], files, { rank: at }))),
  edges: largeEdges
    .trim()
    .split(/\s+/)
    .map((token) => {
      const [pair, references] = token.split(":");
      const [from, to] = pair.split(">");
      return archEdge(from, to, Number(references), UPWARD_LARGE[pair] ?? {});
    }),
  findings: [],
  prs: [],
  release: null,
};

const folder = (name: string, layer: string, files: number, rank: number, path = `src/ledger-core/${name}/**`): ArchPart => ({
  ...part(`ledger-core/${name}`, name, layer, files),
  rank,
  paths: [path],
});

const door = (id: string, layer: string, rank: number): ArchPart => ({ ...part(id, id, layer, 0), rank, paths: [] });

export const ledgerInside: ArchInside = {
  repo: "northwind/ledger",
  root: LEDGER_ROOT,
  part: "ledger-core",
  commit: "4f2c9a1d8e",
  error: null,
  folder: "src/ledger-core",
  parts: [
    folder("index.ts", "Entry", 1, 1, "src/ledger-core/index.ts"),
    folder("posting", "Used by the entry", 38, 2),
    folder("balances", "Used by the entry", 24, 2),
    folder("chart", "Used by the entry", 21, 2),
    folder("journal", "Deeper inside", 29, 3),
    folder("periods", "Deeper inside", 17, 3),
    door("api", "Called from", 0),
    door("payments", "Called from", 0),
    door("ledger-store", "Calls into", 4),
  ],
  doors: ["api", "payments", "ledger-store", "x-svc-postgres"],
  edges: [
    archEdge("api", "ledger-core/index.ts", 22),
    archEdge("payments", "ledger-core/index.ts", 5),
    archEdge("payments", "ledger-core/posting", 2, { sites: [{ path: "src/payments/settle.ts", line: 12 }] }),
    archEdge("ledger-core/index.ts", "ledger-core/posting", 9),
    archEdge("ledger-core/index.ts", "ledger-core/balances", 6),
    archEdge("ledger-core/index.ts", "ledger-core/chart", 4),
    archEdge("ledger-core/posting", "ledger-core/journal", 11),
    archEdge("ledger-core/posting", "ledger-core/periods", 5),
    archEdge("ledger-core/balances", "ledger-core/journal", 7),
    archEdge("ledger-core/journal", "ledger-store", 12),
    archEdge("ledger-core/balances", "ledger-store", 6),
    archEdge("ledger-core/journal", "x-svc-postgres", 1, { sites: [{ path: "src/ledger-core/journal/raw-sql.ts", line: 31 }] }),
    archEdge("ledger-core/periods", "ledger-core/posting", 2, { direction: "up" }),
  ],
  findings: [
    archFinding({
      kind: "port_bypass",
      summary: "Reaches x-svc-postgres without going through ledger-store",
      parts: ["ledger-core/journal", "ledger-store"],
      paths: ["src/ledger-core/journal/raw-sql.ts"],
      edge: { from: "ledger-core/journal", to: "x-svc-postgres" },
      port: "ledger-store",
      declared: true,
    }),
    archFinding({
      kind: "layering",
      summary: "ledger-core/periods imports ledger-core/posting, which sits above it",
      parts: ["ledger-core/periods", "ledger-core/posting"],
      paths: ["src/ledger-core/periods/close.ts"],
      edge: { from: "ledger-core/periods", to: "ledger-core/posting" },
    }),
  ],
};

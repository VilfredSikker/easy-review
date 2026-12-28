import type { Meta, StoryObj } from "@storybook/svelte";
import ArchitectureHarness from "./ArchitectureHarness.svelte";
import { ledgerCompare, ledgerFiles, ledgerInside, ledgerLargeMap, ledgerMap, ledgerOverlay, ledgerPrOverlay } from "$lib/components/repoHome/architecture/archFixture";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { ArchBackend } from "$lib/components/repoHome/architecture/archView.svelte";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";

const meta = {
  title: "Pages/RepoArchitecture",
  component: ArchitectureHarness,
  parameters: { layout: "fullscreen", backgrounds: { default: "app" } },
} satisfies Meta<typeof ArchitectureHarness>;

export default meta;
type Story = StoryObj<typeof meta>;

function backend(map: ArchMap, overlay: ArchOverlay = ledgerPrOverlay): ArchBackend {
  return {
    resources: {
      read(key: ResourceKey) {
        const value: Resource | undefined =
          key.kind === "arch_map"
            ? { kind: "arch_map", ...map }
            : key.kind === "arch_overlay"
              ? { kind: "arch_overlay", ...overlay }
              : key.kind === "arch_files"
                ? { kind: "arch_files", query: key.query, files: ledgerFiles.filter((file) => file.path.includes(key.query.toLowerCase())), more: false }
                : key.kind === "arch_part" && key.part === ledgerInside.part
                  ? { kind: "arch_part", ...ledgerInside }
                  : undefined;
        return value ? { key, version: 1, value } : undefined;
      },
      send: () => Promise.resolve({ changed: [], created: "0" }),
    },
  };
}

export const Ledger: Story = { args: { backend: backend(ledgerMap) } };

export const PartSelected: Story = { args: { backend: backend(ledgerMap), start: { part: "api" } } };

export const WhatItReaches: Story = { args: { backend: backend(ledgerMap), start: { part: "api", trace: "down" } } };

export const BypassSelected: Story = { args: { backend: backend(ledgerMap), start: { edge: { from: "mobile", to: "x-svc-stripe" } } } };

export const OnlyPortBypasses: Story = { args: { backend: backend(ledgerMap), start: { only: ["port_bypass"], hide: ["layer:Front ends"] } } };

export const FullScreen: Story = { args: { backend: backend(ledgerLargeMap), start: { full: true, part: "reconciliation" } } };

export const FullScreenNothingSelected: Story = { args: { backend: backend(ledgerMap), start: { full: true } } };

export const LargeMap: Story = { args: { backend: backend(ledgerLargeMap), start: { q: "recon" } } };

export const PrLens: Story = { args: { backend: backend(ledgerMap), start: { lens: "pr", pr: 421 } } };

export const PrPartSelected: Story = { args: { backend: backend(ledgerMap), start: { lens: "pr", pr: 421, part: "payments" } } };

export const PrRuleBreak: Story = { args: { backend: backend(ledgerMap), start: { lens: "pr", pr: 421, edge: { from: "refund-queue", to: "x-svc-stripe" } } } };

export const PrLoading: Story = { args: { backend: backend(ledgerMap, { ...ledgerOverlay, extracting: true }), start: { lens: "pr", pr: 421 } } };

export const PrStaleMap: Story = { args: { backend: backend(ledgerMap, { ...ledgerPrOverlay, mergeBase: "7d3e5b2a90", mapBehind: 4 }), start: { lens: "pr", pr: 421 } } };

export const PrNotFetched: Story = { args: { backend: backend(ledgerMap), start: { lens: "pr", pr: 433 } } };

export const PrChangesNothing: Story = {
  args: {
    backend: backend(ledgerMap, { ...ledgerOverlay, touched: [], importing: [], newEdges: [], changed: [], unowned: ["docs/setup.md", "README.md"] }),
    start: { lens: "pr", pr: 421 },
  },
};

export const CallSites: Story = { args: { backend: backend(ledgerMap), start: { edge: { from: "mobile", to: "x-svc-stripe" } } } };

export const OutsideSystem: Story = { args: { backend: backend(ledgerMap), start: { part: "x-svc-stripe" } } };

export const PointsUp: Story = { args: { backend: backend({ ...ledgerLargeMap, layersDeclared: false }), start: { edge: { from: "ledger-store", to: "reporting" } } } };

export const SearchByPath: Story = { args: { backend: backend(ledgerMap), start: { q: "refund" } } };

export const DocFreshness: Story = { args: { backend: backend(ledgerMap), start: { lens: "docs" } } };

export const SinceRelease: Story = { args: { backend: backend({ ...ledgerMap, compare: ledgerCompare }), start: { lens: "release" } } };

export const NoMap: Story = {
  args: { backend: backend({ ...ledgerMap, commit: null, parts: [], edges: [], findings: [], prs: [], release: null }) },
};

export const RuntimeMissing: Story = {
  args: { backend: backend({ ...ledgerMap, commit: null, runtime: "missing", parts: [], edges: [], findings: [], prs: [], release: null }) },
};

export const Extracting: Story = { args: { backend: backend({ ...ledgerMap, extracting: true }) } };

export const InsideAPart: Story = { args: { backend: backend(ledgerMap), start: { open: "ledger-core" } } };

export const InsideAPartFolderSelected: Story = { args: { backend: backend(ledgerMap), start: { open: "ledger-core", part: "ledger-core/posting" } } };

export const InsideAPartLoading: Story = { args: { backend: backend(ledgerMap), start: { open: "payments" } } };

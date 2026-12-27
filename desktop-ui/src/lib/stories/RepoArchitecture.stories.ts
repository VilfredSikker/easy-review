import type { Meta, StoryObj } from "@storybook/svelte";
import ArchitecturePage from "$lib/components/repoHome/architecture/ArchitecturePage.svelte";
import { ArchView } from "$lib/components/repoHome/architecture/archView.svelte";
import { LEDGER_ROOT, ledgerCompare, ledgerLargeMap, ledgerMap, ledgerOverlay } from "$lib/components/repoHome/architecture/archFixture";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";

const meta = {
  title: "Pages/RepoArchitecture",
  component: ArchitecturePage,
  parameters: { layout: "fullscreen", backgrounds: { default: "app" } },
} satisfies Meta<typeof ArchitecturePage>;

export default meta;
type Story = StoryObj<typeof meta>;

function view(map: ArchMap, choose: (view: ArchView) => void = () => {}): ArchView {
  const resources = {
    read(key: ResourceKey) {
      const value: Resource | undefined =
        key.kind === "arch_map" ? { kind: "arch_map", ...map } : key.kind === "arch_overlay" ? { kind: "arch_overlay", ...ledgerOverlay } : undefined;
      return value ? { key, version: 1, value } : undefined;
    },
    send: () => Promise.resolve({ changed: [], created: "0" }),
  };
  const built = new ArchView({ resources }, () => ({ remote: "northwind/ledger", root: LEDGER_ROOT }));
  choose(built);
  return built;
}

export const Ledger: Story = { args: { view: view(ledgerMap) } };

export const LargeMap: Story = { args: { view: view(ledgerLargeMap) } };

export const PrOverlayWithDocs: Story = {
  args: {
    view: view(ledgerMap, (built) => {
      built.choosePr(421);
      built.toggleDocs();
    }),
  },
};

export const MainVsRelease: Story = {
  args: {
    view: view({ ...ledgerMap, compare: ledgerCompare }, (built) => {
      built.compareOn = true;
    }),
  },
};

export const RuntimeMissing: Story = {
  args: { view: view({ ...ledgerMap, commit: null, runtime: "missing", parts: [], edges: [], findings: [], prs: [], release: null }) },
};

export const Extracting: Story = { args: { view: view({ ...ledgerMap, extracting: true }) } };

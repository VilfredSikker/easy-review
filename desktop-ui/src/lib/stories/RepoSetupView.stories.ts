import type { Meta, StoryObj } from "@storybook/svelte";
import RepoSetupView from "$lib/components/RepoSetupView.svelte";
import { setup, plan, summary } from "$lib/repoSetupFixture";

const meta = {
  title: "Layout/RepoSetupView",
  component: RepoSetupView,
  parameters: { layout: "centered", backgrounds: { default: "app" } },
} satisfies Meta<typeof RepoSetupView>;

export default meta;
type Story = StoryObj<typeof meta>;

const noop = () => {};
const handlers = { onstart: noop, onlater: noop, onaccept: noop, oneditrules: noop };

export const FirstOpenOffer: Story = {
  args: { setup: setup(), progress: [], ...handlers },
};

export const ChangedFiles: Story = {
  args: {
    setup: setup({ status: "stale", plan: plan({ changed: ["CLAUDE.md"], added: ["AGENTS.md"], leftOut: ["docs/adr/0099-big.md"] }) }),
    progress: [],
    ...handlers,
  },
};

export const Running: Story = {
  args: {
    setup: setup({ status: "running", offer: false, taskId: "setup:1" }),
    progress: ["setup: reading main at 0123456789ab", "setup: setup-digest started"],
    ...handlers,
  },
};

export const Summary: Story = {
  args: {
    setup: setup({ status: "done", offer: false, taskId: "setup:1", plan: plan({ unchanged: true, agentCalls: 0 }), summary }),
    progress: [],
    ...handlers,
  },
};

export const Failed: Story = {
  args: {
    setup: setup({ status: "failed", offer: false, reason: "setup: the digest agent's reply was refused" }),
    progress: [],
    ...handlers,
  },
};

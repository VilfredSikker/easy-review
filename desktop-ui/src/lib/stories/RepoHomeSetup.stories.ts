import type { Meta, StoryObj } from "@storybook/svelte";
import SetupPage from "$lib/components/repoHome/setup/SetupPage.svelte";
import { feedbackRun, lastRun, settings } from "$lib/components/repoHome/setup/setupFixture";
import { plan, setup, summary } from "$lib/repoSetupFixture";

const meta = {
  title: "Repo Home/Setup",
  component: SetupPage,
  parameters: { layout: "fullscreen", backgrounds: { default: "app" } },
} satisfies Meta<typeof SetupPage>;

export default meta;
type Story = StoryObj<typeof meta>;

const noop = () => {};
const base = {
  progress: [],
  local: true,
  perRepo: true,
  rulesHref: "#",
  architectureHref: "#",
  onstart: noop,
  ondismiss: noop,
  onaccept: noop,
  onreadagain: noop,
  oneditrules: noop,
  onsave: async () => true,
};

const ledger = plan({ repo: "northwind/ledger", unchanged: true, agentCalls: 0 });

export const SetUp: Story = {
  args: {
    ...base,
    setup: setup({
      status: "current",
      offer: false,
      plan: ledger,
      summary,
      lastRun: lastRun(),
      instructions: [
        { path: "REVIEW.md", status: "changed" },
        { path: "CLAUDE.md", status: "current" },
        { path: "docs/adr/0001-posting.md", status: "added" },
      ],
      settings: settings(),
    }),
  },
};

export const NeverSetUp: Story = {
  args: {
    ...base,
    setup: setup({
      plan: plan({ repo: "northwind/ledger" }),
      instructions: [{ path: "CLAUDE.md", status: "added" }],
      settings: settings(),
    }),
  },
};

export const GithubFeedbackSkipped: Story = {
  args: {
    ...base,
    setup: setup({
      status: "current",
      offer: false,
      plan: ledger,
      summary,
      lastRun: feedbackRun("skipped: GitHub budget low"),
      settings: settings({ githubFeedbackAgentPass: true }),
    }),
  },
};

export const ReadsPlanned: Story = {
  args: {
    ...base,
    setup: setup({ plan: plan({ repo: "northwind/ledger", githubCalls: 111 }), settings: settings() }),
  },
};

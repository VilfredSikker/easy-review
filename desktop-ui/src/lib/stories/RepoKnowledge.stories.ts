import type { Meta, StoryObj } from "@storybook/svelte";
import KnowledgePage from "$lib/components/repoHome/knowledge/KnowledgePage.svelte";
import { knowledge } from "$lib/components/repoHome/knowledge/knowledgeFixture";

const meta = {
  title: "Pages/RepoKnowledge",
  component: KnowledgePage,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof KnowledgePage>;

export default meta;
type Story = StoryObj<typeof meta>;

const done = () => Promise.resolve(null);
const args = {
  canStamp: true,
  filter: "all" as const,
  docId: undefined,
  docHref: (id: string) => `#${id}`,
  onfilter: () => {},
  onedit: done,
  onrefresh: done,
};

export const Docs: Story = { args: { ...args, knowledge: knowledge() } };

export const PendingText: Story = {
  args: {
    ...args,
    knowledge: knowledge({
      pending: [
        {
          id: "p1",
          docId: "storage-layer",
          kind: "content",
          body: "## What it covers\n\nledger-store owns every write.\n\n## Tables\n\naccounts, postings.",
          reason: "ledger_entries_v1 no longer exists",
          pr: 419,
          run: null,
          fromContributor: false,
          createdAt: "2026-12-01T00:00:00Z",
        },
      ],
    }),
  },
};

export const Empty: Story = { args: { ...args, knowledge: knowledge({ docs: [] }) } };

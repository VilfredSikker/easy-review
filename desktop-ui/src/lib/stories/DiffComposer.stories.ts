import type { Meta, StoryObj } from "@storybook/svelte";
import DiffComposerHarness from "./DiffComposerHarness.svelte";
import { richSnapshot } from "./fixtures";

const meta = {
  title: "Components/DiffComposer",
  component: DiffComposerHarness,
  parameters: { layout: "centered", backgrounds: { default: "app" } },
} satisfies Meta<typeof DiffComposerHarness>;

export default meta;
type Story = StoryObj<typeof meta>;

export const InFlow: Story = {
  args: { placement: { kind: "flow" }, text: "" },
};

export const InFlowDraft: Story = {
  args: { placement: { kind: "flow" }, kind: "note", text: "Hand this to an agent: rename `label`." },
};

export const InFlowSplit: Story = {
  args: { placement: { kind: "flow" }, splitPane: "new" },
};

export const FloatingFallback: Story = {
  args: { placement: { kind: "absolute", topPx: 80 }, text: "Draft kept while scrolled away." },
};

export const DockedFallback: Story = {
  args: { placement: { kind: "sticky" } },
};

export const GitHubCommentOnPr: Story = {
  args: {
    placement: { kind: "flow" },
    text: "Does this need a guard for the empty list?",
    snapshot: { ...richSnapshot, detected_pr_number: 1756 },
  },
};

export const GitHubCommentNoPr: Story = {
  args: {
    placement: { kind: "flow" },
    text: "Does this need a guard for the empty list?",
    snapshot: { ...richSnapshot, detected_pr_number: null, github: null },
  },
};

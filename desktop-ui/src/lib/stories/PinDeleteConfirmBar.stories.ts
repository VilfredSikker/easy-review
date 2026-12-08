import type { Meta, StoryObj } from "@storybook/svelte";
import PinDeleteConfirmBar from "$lib/components/PinDeleteConfirmBar.svelte";

const meta = {
  title: "Browser/PinDeleteConfirmBar",
  component: PinDeleteConfirmBar,
  parameters: { layout: "padded", backgrounds: { default: "app" } },
} satisfies Meta<typeof PinDeleteConfirmBar>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ShortNote: Story = {
  args: {
    target: { id: "ui-story-1", index: 2, text: "Secondary action lacks visual hierarchy." },
    ready: true,
    onConfirm: () => {},
    onCancel: () => {},
    onPointerMoved: () => {},
  },
};

export const LongNote: Story = {
  args: {
    target: {
      id: "ui-story-2",
      index: 14,
      text: "The pricing table header wraps onto two lines at this width and pushes the plan names out of line with their prices; the footnote below repeats the same copy.",
    },
    ready: true,
    onConfirm: () => {},
    onCancel: () => {},
    onPointerMoved: () => {},
  },
};

export const JustRaised: Story = {
  args: {
    target: { id: "ui-story-3", index: 1, text: "Logo is blurry at this size." },
    ready: false,
    onConfirm: () => {},
    onCancel: () => {},
    onPointerMoved: () => {},
  },
};

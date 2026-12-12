import type { Meta, StoryObj } from "@storybook/svelte";
import MainLayoutPlayground from "./MainLayoutPlayground.svelte";

const meta = {
  title: "Pages/MainLayout Playground",
  component: MainLayoutPlayground,
  parameters: { layout: "fullscreen" },
  argTypes: {
    leftRail: {
      control: { type: "select" },
      options: ["expanded", "collapsed", "hidden"],
      description: "Left sidebar state",
    },
    treeRail: {
      control: { type: "boolean" },
      description: "Show file tree panel",
    },
    rightRail: {
      control: { type: "select" },
      options: ["expanded", "collapsed", "hidden"],
      description: "Right panel state",
    },
    terminalOpen: {
      control: { type: "boolean" },
      description: "Show terminal drawer",
    },
    inboxOpen: {
      control: { type: "boolean" },
      description:
        "Seed inbox items (popover opens on click of the Inbox header in the sidebar)",
    },
    shellState: {
      control: { type: "select" },
      options: ["pr", "stale", "local", "tour-empty"],
      description: "Review state the top bar, view bar and banners show",
    },
    mockTerminal: {
      control: { type: "boolean" },
      description:
        "Use visual terminal stand-in (true by default — avoids Tauri invoke crash in Storybook)",
    },
  },
} satisfies Meta<typeof MainLayoutPlayground>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Playground: Story = {
  args: {
    leftRail: "expanded",
    treeRail: true,
    rightRail: "expanded",
    terminalOpen: false,
    inboxOpen: false,
    mockTerminal: true,
  },
};

export const AllPanelsOpen: Story = {
  args: {
    leftRail: "expanded",
    treeRail: true,
    rightRail: "expanded",
    terminalOpen: true,
    inboxOpen: false,
    mockTerminal: true,
  },
};

export const RightRailCollapsed: Story = {
  args: {
    leftRail: "expanded",
    treeRail: true,
    rightRail: "collapsed",
    terminalOpen: false,
    inboxOpen: false,
    mockTerminal: true,
  },
};

export const TerminalOpen: Story = {
  args: {
    leftRail: "expanded",
    treeRail: true,
    rightRail: "expanded",
    terminalOpen: true,
    inboxOpen: false,
    mockTerminal: true,
  },
};

export const StalePr: Story = {
  args: { ...Playground.args, shellState: "stale" },
};

export const LocalBranch: Story = {
  args: { ...Playground.args, shellState: "local" },
};

export const TourEmpty: Story = {
  args: { ...Playground.args, shellState: "tour-empty" },
};

export const MinimalChromeOnly: Story = {
  args: {
    leftRail: "hidden",
    treeRail: false,
    rightRail: "hidden",
    terminalOpen: false,
    inboxOpen: false,
    mockTerminal: true,
  },
};

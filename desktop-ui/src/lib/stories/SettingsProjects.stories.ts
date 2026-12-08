import type { Meta, StoryObj } from "@storybook/svelte";
import SettingsProjectsHarness from "./SettingsProjectsHarness.svelte";
import { nineProjects } from "./settingsProjectsFixtures";

const meta = {
  title: "Settings/Projects",
  component: SettingsProjectsHarness,
  parameters: { layout: "fullscreen", backgrounds: { default: "app" } },
  args: { projects: nineProjects },
} satisfies Meta<typeof SettingsProjectsHarness>;

export default meta;
type Story = StoryObj<typeof meta>;

export const NineProjects: Story = {};

export const OneProject: Story = { args: { projects: nineProjects.slice(0, 1) } };

export const NoProjects: Story = { args: { projects: [] } };

export const Searching: Story = { args: { query: "ignore" } };

export const SaveFails: Story = { args: { failing: true } };

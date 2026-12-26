import type { Meta, StoryObj } from "@storybook/svelte";
import RepoHomeHeader from "$lib/components/repoHome/RepoHomeHeader.svelte";
import type { Project } from "$lib/protocol/generated/Project";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";

const ledger: Project = {
  id: "ledger",
  name: "ledger",
  rootPath: "/work/northwind/ledger",
  remote: "northwind/ledger",
  remoteOnly: false,
  autoTriageMaxDiffKb: 0,
  reviewIgnoreGlobs: [],
};

const current: RepoSetup = {
  root: ledger.rootPath,
  status: "current",
  reason: null,
  detail: null,
  offer: false,
  plan: null,
  taskId: null,
  summary: null,
  lastRun: null,
  instructions: [],
  settings: null,
};

const meta = {
  title: "Pages/RepoHome",
  component: RepoHomeHeader,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof RepoHomeHeader>;

export default meta;
type Story = StoryObj<typeof meta>;

export const WithRemote: Story = {
  args: { project: ledger, head: { root: ledger.rootPath, branch: "main", sha: "4f2c9a1d8e" }, setup: current },
};

export const WithoutRemote: Story = {
  args: { project: { ...ledger, remote: null }, head: null, setup: null },
};

import type { Meta, StoryObj } from "@storybook/svelte";
import RepoHomeHeader from "$lib/components/repoHome/RepoHomeHeader.svelte";
import type { ProjectView } from "$lib/pageTypes";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";

const ledger: ProjectView = {
  id: "ledger",
  name: "ledger",
  root_path: "/work/northwind/ledger",
  remote: "northwind/ledger",
  is_active: true,
  local_branches: [],
  auto_branches: [],
  saved_prs: [],
  my_prs: [],
  prs_to_review: [],
  recent_prs: [],
  recently_merged: [],
};

const current: RepoSetup = {
  root: ledger.root_path,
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
  args: { project: ledger, head: { root: ledger.root_path, branch: "main", sha: "4f2c9a1d8e" }, setup: current },
};

export const WithoutRemote: Story = {
  args: { project: { ...ledger, remote: null }, head: null, setup: null },
};

import type { Meta, StoryObj } from "@storybook/svelte";
import OverviewPage from "$lib/components/repoHome/overview/OverviewPage.svelte";
import { OverviewData } from "$lib/repoHome/overviewData";
import { EVERYTHING_WAITING, LEDGER_PROJECT, ROOT, WAITING_FROM_VOTES } from "$lib/repoHome/overviewFixtures";
import { RunHistory } from "$lib/repoHome/runHistory";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";

function viewOf(values: Record<string, Resource>, setup: RepoSetup | null = null) {
  const backend = {
    resources: {
      read: (key: ResourceKey) => (values[key.kind] ? { key, version: 1, value: values[key.kind] } : undefined),
    },
  };
  return new OverviewData(backend, { project: LEDGER_PROJECT, root: ROOT, setup, runs: new RunHistory() }, () =>
    Date.parse("2026-12-25T12:00:00Z"),
  ).view;
}

const EMPTY: Record<string, Resource> = {
  knowledge: { kind: "knowledge", repo: LEDGER_PROJECT.remote ?? "", docs: [], pending: [], staleThresholdPct: 30, head: null, damaged: false },
  memory: { kind: "memory", repo: "", entries: [], notSent: 0, waitingFromPr: 0, counts: { waiting: 0, kept: 0, disabled: 0, rejected: 0 } },
  analytics: {
    ...(EVERYTHING_WAITING.analytics as Extract<Resource, { kind: "analytics" }>),
    reviews_by_flow: [],
    dismissed_by_category: [],
    memory_helping: { proposals_kept: 0, proposals_rejected: 0, reviews_recorded: 0, reviews_with_memory: 0, reviews_with_out_of_date_doc: 0 },
  },
  activity: { kind: "activity", repo: "", entries: [], byArea: [], byTrigger: [], damaged: false, hasOlder: false },
  jobs: { kind: "jobs", ai_replies: [], arena_runs: [], review_flows: [], triage: [], tasks: [], pr_list_refresh: false },
  repo_findings: { kind: "repo_findings", repo: "", findings: [] },
  prs: { kind: "prs", rows: [], fetchedAtMs: null, projects: [] },
};

const links = {
  knowledge: (doc?: string) => `#knowledge/${doc ?? ""}`,
  memory: "#memory",
  analytics: "#analytics",
  activity: "#activity",
  setup: "#setup",
};

const meta = {
  title: "Pages/RepoHomeOverview",
  component: OverviewPage,
  parameters: { layout: "fullscreen" },
  args: {
    links,
    onrefresh: () => Promise.resolve(),
    ondecide: () => Promise.resolve(),
    onopenfinding: () => Promise.resolve(),
    onopenpr: () => Promise.resolve(),
  },
} satisfies Meta<typeof OverviewPage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Empty: Story = { args: { view: viewOf(EMPTY) } };

export const SetupNeverRan: Story = { args: { view: viewOf(EMPTY, { status: "never_set_up" } as RepoSetup) } };

export const EverythingWaiting: Story = { args: { view: viewOf(EVERYTHING_WAITING) } };

export const WaitingFromGithubVotes: Story = { args: { view: viewOf(WAITING_FROM_VOTES) } };

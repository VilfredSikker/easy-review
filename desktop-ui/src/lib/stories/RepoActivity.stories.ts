import type { Meta, StoryObj } from "@storybook/svelte";
import ActivityPage from "$lib/components/repoHome/activity/ActivityPage.svelte";
import type { ActivityData } from "$lib/components/repoHome/activity/activityReader";
import type { Activity } from "$lib/protocol/generated/Activity";
import type { ActivityRow } from "$lib/protocol/generated/ActivityRow";

const hoursAgo = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString();

const entry = (id: string, hours: number, over: Partial<ActivityRow>): ActivityRow => ({
  id,
  at: hoursAgo(hours),
  area: "memory",
  change: { kind: "memory_added", subjects: ["amounts-in-minor-units"] },
  trigger: { kind: "review_run", run: "r-421", pr: 421, flow: "deep" },
  result: "waiting",
  canUndo: false,
  ...over,
});

const journal: Activity = {
  repo: "northwind/ledger",
  damaged: false,
  hasOlder: true,
  entries: [
    entry("4", 1, {}),
    entry("3", 3, {
      area: "map",
      change: { kind: "map_extracted", subjects: ["warnings:0"] },
      trigger: { kind: "watcher", reason: "head_moved" },
      result: "applied",
    }),
    entry("2", 26, {
      area: "setup",
      change: { kind: "setup_written", subjects: ["memory", "repo_profile", "risk_rules", "knowledge"] },
      trigger: { kind: "setup_run", run: "run-1" },
      result: "applied",
      canUndo: true,
    }),
    entry("1", 50, {
      area: "knowledge",
      change: { kind: "knowledge_pending_kept", subjects: ["payments-flow"] },
      trigger: { kind: "user", action: "refresh_knowledge" },
      result: "kept_after_edit",
    }),
  ],
  byArea: [
    { area: "knowledge", entries: 1 },
    { area: "memory", entries: 1 },
    { area: "map", entries: 1 },
    { area: "setup", entries: 1 },
  ],
  byTrigger: [
    { trigger: "review_run", entries: 1 },
    { trigger: "user", entries: 1 },
    { trigger: "setup_run", entries: 1 },
    { trigger: "watcher", entries: 1 },
  ],
};

const data = (activity: Activity | null): ActivityData => ({
  activity,
  showOlder: async () => {},
  undoRun: async () => {},
  startNewJournal: async () => {},
});

const args = { hasRemote: true, trigger: "all", area: "everything", run: null, onfilter: () => {}, onselect: () => {} } as const;

const meta = {
  title: "Repo Home/Activity",
  component: ActivityPage,
  parameters: { layout: "fullscreen", backgrounds: { default: "app" } },
} satisfies Meta<typeof ActivityPage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Journal: Story = { args: { ...args, data: data(journal) } };
export const Damaged: Story = { args: { ...args, data: data({ ...journal, entries: [], damaged: true }) } };
export const Empty: Story = { args: { ...args, data: data({ ...journal, entries: [], hasOlder: false }) } };

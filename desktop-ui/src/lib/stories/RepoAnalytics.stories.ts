import type { Meta, StoryObj } from "@storybook/svelte";
import { analyticsView } from "$lib/components/overview/overviewAnalytics";
import AnalyticsPage from "$lib/components/repoHome/analytics/AnalyticsPage.svelte";

const view = analyticsView({
  reviews_by_flow: [
    { flow: "default", reviews: 41, findings: 318, kept: 197, dismissed: 99, median_ms: 360_000, wall_ms: 7_800_000 },
    { flow: "deep", reviews: 9, findings: 121, kept: 86, dismissed: 27, median_ms: 840_000, wall_ms: 13_200_000 },
  ],
  reviews_by_depth: [{ depth: "standard", reviews: 41 }],
  by_kind: [
    { category: "correctness", raised: 142, kept: 111, dismissed: 31, top_reason: "Already handled by the caller", top_dismissal: "wrong" },
  ],
  findings: { kept: 283, dismissed_wrong: 60, dismissed_intentional: 30, dismissed_does_not_matter: 36 },
  time_to_decide: { timed: 300, not_timed: 9, median_ms: 360_000, p90_ms: 3_600_000 },
  dismissed_by_category: [{ category: "tests", dismissed: 23, decided: 40 }],
  unreadable_buckets: 0,
  memory_helping: {
    proposals_kept: 14,
    proposals_rejected: 6,
    reviews_recorded: 30,
    reviews_with_memory: 22,
    reviews_with_out_of_date_doc: 5,
  },
  by_part: [{ part: "store", label: "ledger-store", prs: 7, findings: 61, kept: 43, dismissed: 12 }],
});

const meta = {
  title: "Pages/RepoAnalytics",
  component: AnalyticsPage,
  parameters: { layout: "fullscreen" },
  args: { range: "30", view, onrange: () => {}, onexport: () => {} },
} satisfies Meta<typeof AnalyticsPage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Counted: Story = {};

export const Loading: Story = { args: { view: null } };

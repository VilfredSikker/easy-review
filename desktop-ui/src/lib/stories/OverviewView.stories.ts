import type { Meta, StoryObj } from "@storybook/svelte";
import OverviewView from "$lib/components/overview/OverviewView.svelte";
import type { PageView } from "$lib/pageTypes";
import {
  githubStatusOpen,
  localBranchEmptyBucketSnapshot,
  richSnapshot,
  tabsWorkingActive,
} from "./fixtures";
import { botConversation } from "./botCommentFixtures";

const minutesAgo = (m: number) => new Date(Date.now() - m * 60_000).toISOString();

const prBody = `\`deploy-staging / deploy-db\` has been failing on main since #1745.

> [!WARNING]
> Anyone who ran the Hyperscale PR locally must run \`just reseed\` before pulling this.

- [x] Reproduced the staging error
- [ ] Deploy to staging and confirm deploy-db passes

Fixes https://linear.app/acme/issue/DEV-298 · Follow-up: #1758`;

const onPr: PageView = {
  ...richSnapshot,
  pr: null,
  tabs: [{ ...tabsWorkingActive[0], pr_number: githubStatusOpen.number }],
  github: {
    ...githubStatusOpen,
    body: prBody,
    created_at: minutesAgo(21),
    merge_state_status: "CLEAN",
    reviewers: [
      { reviewer: "martin", is_team: false, requested: false, state: "APPROVED" },
      { reviewer: "Copilot", is_team: false, requested: false, state: "COMMENTED" },
      { reviewer: "owner/backend", is_team: true, requested: true, state: null },
    ],
    recent_reviews: [
      { author: "martin", state: "APPROVED", body: "", submitted_at: minutesAgo(12) },
      { author: "copilot-pull-request-reviewer", state: "COMMENTED", body: "Two notes on the schema.", submitted_at: minutesAgo(20) },
    ],
    checks: [
      ...githubStatusOpen.checks,
      { name: "cleanup preview", status: "PENDING", conclusion: "", url: null },
    ],
  },
  ai: { ...richSnapshot.ai, review_created_at: minutesAgo(19) },
};

const meta = {
  title: "Overview/Page",
  component: OverviewView,
  parameters: { layout: "fullscreen", backgrounds: { default: "app" } },
} satisfies Meta<typeof OverviewView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const PullRequest: Story = {
  args: { snapshot: onPr, repoLinks: { analytics: "/repo/ledger/analytics", memory: "/repo/ledger/memory" } },
};

export const LocalBranch: Story = { args: { snapshot: { ...richSnapshot, pr: null, github: null } } };

export const EmptyBucket: Story = { args: { snapshot: localBranchEmptyBucketSnapshot } };

const withBots: PageView = {
  ...onPr,
  github: onPr.github && {
    ...onPr.github,
    comments_count: botConversation.comments_count,
    recent_comments: botConversation.recent_comments,
  },
};

export const BotComments: Story = { args: { snapshot: withBots } };

const longToken = "x".repeat(140);
const longBranch = "feature/very-long-branch-name-that-keeps-going-" + "segment-".repeat(14) + "end";
const longBody = `${prBody}

https://example.com/${"path/".repeat(30)}file.html

\`\`\`ts
const veryLongLine = "${"abcdefghij".repeat(20)}";
\`\`\`

| a | b | c | d | e | f | g | h |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ${longToken} | ${longToken} | 1 | 2 | 3 | 4 | 5 | 6 |
`;

const longContentSnapshot: PageView = {
  ...onPr,
  github: onPr.github && {
    ...onPr.github,
    title: `Fix ${longToken}`,
    head_ref: longBranch,
    base_ref: "release/" + "base-".repeat(20),
    body: longBody,
    labels: [longToken],
    checks: [
      ...onPr.github.checks,
      { name: `ci / ${longToken}`, status: "COMPLETED", conclusion: "FAILURE", url: "https://example.com", started_at: null, completed_at: null, duration_secs: 3725, description: longToken },
    ],
    reviewers: [
      ...(onPr.github.reviewers ?? []),
      { reviewer: longToken, is_team: false, requested: false, state: "CHANGES_REQUESTED" },
    ],
    recent_comments: [
      { author: "maria-c", body: `${longToken}\n\n${longBody}`, created_at: minutesAgo(5), url: "https://example.com/c" },
    ],
  },
};

export const LongContent: Story = { args: { snapshot: longContentSnapshot } };

export const Narrow: Story = {
  args: { snapshot: onPr },
  parameters: { viewport: { defaultViewport: "mobile2" } },
};

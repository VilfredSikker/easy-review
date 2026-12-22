import type { Meta, StoryObj } from "@storybook/svelte";
import LogView from "$lib/components/LogView.svelte";
import type { Log, LogItem } from "$lib/types";

const hour = (n: number) => new Date(Date.now() - n * 3_600_000).toISOString();

function item(over: Partial<LogItem>): LogItem {
  return {
    id: "i",
    kind: "note",
    file: "crates/er-service/src/log_resource.rs",
    line: 42,
    line_end: null,
    side: "new",
    author: "You",
    at: hour(6),
    title: "",
    body_markdown: "",
    severity: null,
    status: "open",
    commit: "9f1c2ab7e0d4",
    code_at_the_time: [],
    events: [],
    ...over,
  };
}

const log: Log = {
  entries: [
    {
      entry: "item",
      ...item({
        id: "f1",
        kind: "finding",
        author: "AI",
        at: hour(9),
        title: "Version ignores the PR section",
        body_markdown: "The Log reads commits from the PR, so its version must move with it.",
        severity: "high",
        status: "resolved",
        code_at_the_time: [
          { text: "pub fn log_version(content: &TabContent) -> u64 {", own: false },
          { text: "    content.ai.revision", own: true },
          { text: "}", own: false },
        ],
        events: [
          { kind: "reply", at: hour(8), author: "AI", body_markdown: "Fixed by taking the max of the three.", id: "r1", disposition: null, commit: null },
          { kind: "resolved", at: hour(7), author: "", body_markdown: "", id: null, disposition: "fixed", commit: null },
          { kind: "linked_commit", at: hour(7), author: "", body_markdown: "", id: null, disposition: null, commit: "9f1c2ab7e0d4" },
        ],
      }),
    },
    { entry: "commit", sha: "9f1c2ab7e0d4", short_sha: "9f1c2ab", subject: "Move the Log version with the diff and PR", author: "dev", at: hour(7), items: ["f1"] },
    {
      entry: "item",
      ...item({
        id: "n1",
        body_markdown: "Should a dismissed finding keep its code at the time?",
        kind: "question",
        status: "changed_since",
        line: 310,
        line_end: 314,
        code_at_the_time: [
          { text: "fn dismissed_item(key: &str, record: &FindingDisposition) -> wire::LogItem {", own: true },
          { text: "    let dismissal = wire::LogEvent {", own: true },
        ],
        events: [{ kind: "lines_changed", at: "", author: "", body_markdown: "", id: null, disposition: null, commit: null }],
      }),
    },
    {
      entry: "item",
      ...item({
        id: "d1",
        kind: "finding",
        author: "AI",
        at: "",
        title: "Unbounded cache",
        severity: "low",
        status: "dismissed",
        commit: null,
        events: [{ kind: "dismissed", at: hour(2), author: "", body_markdown: "Tabs are few.", id: null, disposition: "does_not_matter", commit: null }],
      }),
    },
    {
      entry: "item",
      ...item({ id: "c1", kind: "comment", author: "octocat", at: hour(1), body_markdown: "Nit: name this `entry_at`.", status: "detached", commit: null }),
    },
  ],
};

const meta = {
  title: "Pages/LogView",
  component: LogView,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof LogView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Populated: Story = { args: { logOverride: log } };

export const Empty: Story = { args: { logOverride: { entries: [] } } };

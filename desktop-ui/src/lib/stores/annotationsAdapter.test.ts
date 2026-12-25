import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { AiAnnotations } from "$lib/protocol/generated/AiAnnotations";
import type { BrowserAnnotationRow } from "$lib/protocol/generated/BrowserAnnotationRow";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import type { Ai, PageView, ThreadMessage, ThreadView } from "$lib/pageTypes";
import type { PendingPaint } from "./annotationWrites";
import { AnnotationsAdapter, JOBS, annotationsKey, browserAnnotationsKey } from "./annotationsAdapter";
import { diffKey } from "./diffAdapter";
import { resourceKeyId } from "./resourceStore";

const TAB = 3;
const here = dirname(fileURLToPath(import.meta.url));

const message = (id: string, body: string): ThreadMessage => ({
  id,
  author: "You",
  kind: "you",
  timestamp: "t1",
  body_markdown: body,
});

function ai(): AiAnnotations {
  const finding = {
    id: "f-1", file: "src/a.rs", line: 2, hunk_index: 0, severity: "high", confidence: "confirmed",
    arbiter_verdict: null, arbiter_rationale: null, lens_category: "", resolved: false,
    expert_label: null, agent_label: "General", raised_by: [], providers: [], security_stage: false, pre_existing: false, mark: null,
    title: "A defect", message_markdown: "", promoted_to: null, thread_id: null, responses: [],
  };
  const root = { ...message("q-1", "why?"), origin: null, source: null, editable: null, deletable: null };
  const thread = {
    id: "q-1", kind: "question", file: "src/a.rs", line: 2, side: "RIGHT", source: "local",
    stale: false, resolved: false, root, replies: [], promoted_to: null, github_id: null,
  };
  const counts = { high: 1, med: 0, low: 0, local_comment_count: 0, github_comment_count: 0, comments: 0, questions: 1, notes: 0 };
  const arbiter = { arbiter_dropped: 0, arbiter_merged: 0, arbiter_unmatched: 0, arbiter_regraded: 0, not_posted: 0, recurring: 0, round: null, step_back: null };
  return {
    fresh: true, stale_reason: null, summary_markdown: null, agent_summaries: {}, ...counts, ...arbiter,
    threads: [thread], findings: [finding], file_risks: [], resolved_findings: [], dropped_findings: [],
    min_trust_default: "informational", review_created_at: null, review_diff_hash: null,
    has_review_json: true, eligible_comment_count: 0, accepted_to_validate: 0, triage: null, checklist: null, diagrams: [], diagram_presets: [],
    open: { must_fix: 1, nits: 0, pre_existing: 0, all_answered: false },
  };
}

const THINKING = "…thinking";

function appSnapshot(mode = "branch"): PageView {
  const joined = ai() as unknown as Ai;
  const pending: ThreadMessage = { id: "", author: "ai", kind: "ai", timestamp: "", body_markdown: THINKING };
  joined.threads[0].replies = [{ ...pending, origin: "thread_reply" }];
  const response = { ...pending, author: "AI", origin: "finding_response" as const, editable: false, deletable: false };
  joined.findings[0].responses = [response];
  return { mode, ai: joined, tour: null, other_bucket: null } as unknown as PageView;
}

function holding(values: [ResourceKey, Resource][]): { get: (key: ResourceKey) => Versioned<Resource> | undefined } {
  const held = new Map(values.map(([key, value]) => [resourceKeyId(key), { key, version: 1, value }]));
  return { get: (key) => held.get(resourceKeyId(key)) };
}

const inFlight: Resource = {
  kind: "jobs",
  ai_replies: [
    { target: "q-1", ai_action: "ask", started_at_ms: 1 },
    { target: "finding:f-1", ai_action: null, started_at_ms: 1 },
  ],
  arena_runs: [],
  review_flows: [],
  tasks: [],
  triage: [],
};
const annotations: Resource = { kind: "annotations", ai: ai(), tour: { available: false, fresh: false, scope: "branch", title: "", overviewMarkdown: "", pillars: [], createdAt: "", diffHash: "" }, other_bucket: null, view: { repo_root: "/repo", pr_number: null, branch: "", mode: "branch" } };

const diffIn = (mode: string): Resource => ({ kind: "diff", mode }) as unknown as Resource;

function adapter(values: [ResourceKey, Resource][]): AnnotationsAdapter {
  return new AnnotationsAdapter({ store: holding(values), activeKey: () => TAB });
}

function thinking(snapshot: PageView): [number, number] {
  const replies = snapshot.ai.threads[0].replies.filter((r) => r.body_markdown === THINKING);
  const responses = snapshot.ai.findings[0].responses.filter((r) => r.body_markdown === THINKING);
  return [replies.length, responses.length];
}

describe("the annotations adapter", () => {
  it("shows exactly one thinking reply per in-flight reply", () => {
    for (const fetched of [true, false]) {
      const values: [ResourceKey, Resource][] = [[JOBS, inFlight]];
      if (fetched) values.push([annotationsKey(TAB), annotations]);
      const shown = adapter(values).overlay(appSnapshot());
      expect(thinking(shown), `annotations ${fetched ? "held" : "not held"}`).toEqual([1, 1]);
    }
  });

  it("draws the in-flight replies from jobs, and none once jobs drops them", () => {
    const running = adapter([[JOBS, inFlight], [annotationsKey(TAB), annotations]]);
    const shown = running.overlay(appSnapshot());
    expect(shown.ai.threads[0].replies.at(-1)?.ai_action).toBe("ask");
    expect(running.threads()?.[0].replies.map((r) => r.body_markdown)).toEqual([THINKING]);

    const answered = adapter([[JOBS, { kind: "jobs", ai_replies: [], arena_runs: [], review_flows: [], tasks: [], triage: [] }], [annotationsKey(TAB), annotations]]);
    expect(thinking(answered.overlay(appSnapshot()))).toEqual([0, 0]);
  });

  // The view's own mode can say History while diff(tab) shows Branch.
  it("reads annotations(tab) while diff(tab) shows a view the workspace loads, whatever the view's mode", () => {
    const held = adapter([[JOBS, inFlight], [annotationsKey(TAB), annotations], [diffKey(TAB), diffIn("branch")]]);
    const raw = appSnapshot("history");
    const shown = held.overlay(raw);
    expect(shown).not.toBe(raw);
    expect(shown.ai.threads[0].replies.at(-1)?.ai_action).toBe("ask");
    expect(held.threads()?.[0].replies.map((r) => r.body_markdown)).toEqual([THINKING]);
    expect(held.fetchedTab()).toBe(TAB);
  });

  // The workspace loads every view, History included, so a visit to History
  // and back reads annotations(tab) throughout, whatever the view's own mode
  // says.
  it("reads the AI cards, tour and threads from annotations(tab) in History, then Branch", () => {
    const values = new Map<string, Versioned<Resource>>();
    const put = (key: ResourceKey, value: Resource) => values.set(resourceKeyId(key), { key, version: 1, value });
    const shown = new AnnotationsAdapter({ store: { get: (key) => values.get(resourceKeyId(key)) }, activeKey: () => TAB });
    const fetched = ai();
    fetched.summary_markdown = "fetched";
    const tour = (annotations as { tour: unknown }).tour;
    put(JOBS, inFlight);
    put(annotationsKey(TAB), { ...annotations, ai: fetched } as Resource);
    for (const view of ["history", "branch"]) {
      put(diffKey(TAB), diffIn(view));
      const card = shown.overlay(appSnapshot("history"));
      expect(card.ai.summary_markdown, view).toBe("fetched");
      expect(card.tour, view).toEqual(tour as never);
      expect(shown.threads()?.[0].replies.map((r) => r.body_markdown), view).toEqual([THINKING]);
      expect(shown.fetchedTab(), view).toBe(TAB);
    }
  });

  it("draws the pending writes on threads() and the overlay, a row the server holds once", () => {
    const held = ai().threads[0] as unknown as ThreadView;
    const painted = (id: string, body: string): ThreadView => ({ ...held, id, root: { ...held.root, id, body_markdown: body } });
    const paint: PendingPaint = {
      threads: [painted("q-1", "painted again"), painted("q-2", "pending question")],
      replies: [{ parentId: "q-1", reply: message("q-3", "pending reply") }],
      hidden: [],
    };
    const shown = new AnnotationsAdapter({
      store: holding([[annotationsKey(TAB), annotations]]),
      activeKey: () => TAB,
      paints: () => [paint],
    });
    const drawn = (threads: readonly ThreadView[] | null | undefined) =>
      threads?.map((t) => [t.id, t.root.body_markdown, ...t.replies.map((r) => r.body_markdown)]);
    const expected = [["q-1", "why?", "pending reply"], ["q-2", "pending question"]];
    expect(drawn(shown.threads())).toEqual(expected);
    expect(drawn(shown.overlay(appSnapshot()).ai.threads)).toEqual(expected);
  });

  it("reads the browser annotations and their load error from browser_annotations(tab)", () => {
    const row = { id: "ba-00000000000000a1", number: 4, text: "here" } as unknown as BrowserAnnotationRow;
    const held: Resource = { kind: "browser_annotations", rows: [row], error: null };
    const values: [ResourceKey, Resource][] = [
      [annotationsKey(TAB), annotations],
      [browserAnnotationsKey(TAB), held],
    ];
    const shown = adapter(values).overlay(appSnapshot());
    expect(shown.browser_annotations).toBe(held as never);
    expect(adapter(values).overlay(appSnapshot()).browser_annotations).toBe(held as never);
    expect("ui_annotations" in shown).toBe(false);

    const failed = adapter([
      [annotationsKey(TAB), annotations],
      [browserAnnotationsKey(TAB), { kind: "browser_annotations", rows: [], error: "browser-annotations.json is damaged" }],
    ]).overlay(appSnapshot());
    expect(failed.browser_annotations?.error).toBe("browser-annotations.json is damaged");
  });

  it("leaves thread order to the server", () => {
    const source = readFileSync(join(here, "annotationsAdapter.ts"), "utf8");
    expect(source).not.toMatch(/\.sort\(|\.toSorted\(/);
  });
});

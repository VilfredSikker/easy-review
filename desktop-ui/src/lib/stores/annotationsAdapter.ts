import type { AiAnnotations } from "$lib/protocol/generated/AiAnnotations";
import type { Annotations } from "$lib/protocol/generated/Annotations";
import type { Jobs } from "$lib/protocol/generated/Jobs";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { UiAnnotation as WireUiAnnotation } from "$lib/protocol/generated/UiAnnotation";
import type {
  AiAction,
  Ai,
  PageView,
  FindingResponseView,
  FlatFinding,
  OtherBucketView,
  ThreadMessage,
  ThreadView,
  TourView,
  UiAnnotation,
} from "$lib/pageTypes";
import { withPending, type PendingPaint } from "./annotationWrites";
import type { ResourceStore } from "./resourceStore";
import { shallowEqual } from "./viewShare";

export const JOBS: ResourceKey = { kind: "jobs" };

export function annotationsKey(tab: TabKey): ResourceKey {
  return { kind: "annotations", tab };
}

export function uiAnnotationsKey(tab: TabKey): ResourceKey {
  return { kind: "ui_annotations", tab };
}

function thinkingReply(aiAction: string | null): ThreadMessage {
  const reply: ThreadMessage = { id: "", author: "ai", kind: "ai", timestamp: "", body_markdown: "…thinking" };
  return { ...reply, origin: "thread_reply", ...(aiAction ? { ai_action: aiAction as AiAction } : {}) };
}

const THINKING_RESPONSE: FindingResponseView = {
  id: "",
  author: "AI",
  kind: "ai",
  timestamp: "",
  body_markdown: "…thinking",
  origin: "finding_response",
  editable: false,
  deletable: false,
};

/**
 * `annotations(tab)`'s AI slice with the in-flight replies of `jobs` joined
 * on: a "…thinking" reply after a thread's last, and a "…thinking" response
 * after a finding's, keyed as `jobs` keys them.
 */
export function joinJobs(ai: AiAnnotations, jobs: Jobs | null): Ai {
  const pending = new Map((jobs?.ai_replies ?? []).map((job) => [job.target, job]));
  const thread = (t: ThreadView): ThreadView => {
    const job = pending.get(t.id);
    return job ? { ...t, replies: [...t.replies, thinkingReply(job.ai_action)] } : t;
  };
  const finding = (f: FlatFinding): FlatFinding =>
    pending.has(`finding:${f.id}`) ? { ...f, responses: [...(f.responses ?? []), THINKING_RESPONSE] } : f;
  const wire = ai as unknown as Ai;
  return {
    ...wire,
    threads: mapKept(wire.threads, thread),
    findings: mapKept(wire.findings, finding),
    resolved_findings: mapKept(wire.resolved_findings, finding),
    dropped_findings: mapKept(wire.dropped_findings, finding),
  };
}

function mapKept<T>(items: T[], fn: (item: T) => T): T[] {
  const next = items.map(fn);
  return next.every((item, i) => item === items[i]) ? items : next;
}

const parsedUi = new WeakMap<readonly WireUiAnnotation[], UiAnnotation[]>();

export function uiRows(rows: readonly WireUiAnnotation[]): UiAnnotation[] {
  const held = parsedUi.get(rows);
  if (held) return held;
  const parsed = rows.map(({ dom_context_json, ...row }) => ({
    ...row,
    dom_context: dom_context_json ? (JSON.parse(dom_context_json) as UiAnnotation["dom_context"]) : null,
  }));
  parsedUi.set(rows, parsed);
  return parsed;
}

interface AiMemo {
  wire: AiAnnotations;
  jobs: Jobs | null;
  paints: readonly PendingPaint[];
  ai: Ai;
}

function samePaints(a: readonly PendingPaint[], b: readonly PendingPaint[]): boolean {
  return a.length === b.length && a.every((paint, i) => paint === b[i]);
}

interface AnnotationsAdapterDeps {
  store: Pick<ResourceStore, "get">;
  activeKey: () => TabKey | null;
  paints?: () => readonly PendingPaint[];
}

export class AnnotationsAdapter {
  constructor(private readonly deps: AnnotationsAdapterDeps) {}

  fetchedTab(): TabKey | null {
    return this.deps.activeKey();
  }

  private held(): Annotations | null {
    const key = this.fetchedTab();
    if (key === null) return null;
    const held = this.deps.store.get(annotationsKey(key))?.value;
    return held?.kind === "annotations" ? held : null;
  }

  private jobs(): Jobs | null {
    const held = this.deps.store.get(JOBS)?.value;
    return held?.kind === "jobs" ? held : null;
  }

  private memo: AiMemo | null = null;

  private ai(held: Annotations): Ai {
    const jobs = this.jobs();
    const paints = this.deps.paints?.() ?? [];
    const memo = this.memo;
    if (memo && memo.wire === held.ai && memo.jobs === jobs && samePaints(memo.paints, paints)) return memo.ai;
    const joined = withPending(joinJobs(held.ai, jobs), paints);
    const ai = memo && shallowEqual(memo.ai, joined) ? memo.ai : joined;
    this.memo = { wire: held.ai, jobs, paints, ai };
    return ai;
  }

  threads(): ThreadView[] | null {
    const held = this.held();
    return held ? this.ai(held).threads : null;
  }

  overlay(raw: PageView): PageView {
    const held = this.held();
    if (!held) return raw;
    const key = this.deps.activeKey();
    const ui = key === null ? undefined : this.deps.store.get(uiAnnotationsKey(key))?.value;
    return {
      ...raw,
      ai: this.ai(held),
      tour: held.tour as TourView,
      other_bucket: held.other_bucket as OtherBucketView | null,
      ...(ui?.kind === "ui_annotations" ? { ui_annotations: uiRows(ui.rows) } : {}),
    };
  }
}

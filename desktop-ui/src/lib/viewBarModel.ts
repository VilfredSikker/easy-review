// ADR 0177
import { annotationCounts, type AnnotationCounts } from "./annotationCounts";
import { commentThreadsFromDiff } from "./commentVisibility";
import { themeByName } from "./themes";
import type { ReviewPageName as ReviewPage } from "./nav/routes";
import type { PageView, GithubStatusRecord } from "./pageTypes";

const OPPOSITE_THEME: Record<string, string> = {
  graphite: "daylight",
  slate: "daylight",
  midnight: "daylight",
  ember: "paper",
  "contrast-dark": "contrast-light",
  daylight: "graphite",
  paper: "ember",
  "contrast-light": "contrast-dark",
};

export function themeToggleTarget(current: string | null | undefined, previous: string | null): string {
  const now = themeByName(current);
  if (previous) {
    const prev = themeByName(previous);
    if (prev.light !== now.light) return prev.name;
  }
  return OPPOSITE_THEME[now.name] ?? (now.light ? "graphite" : "daylight");
}

export interface ApproveGate {
  visible: boolean;
  enabled: boolean;
  reason: string | null;
}

// ADR 0040
export function approveGate(github: GithubStatusRecord | null | undefined, submitting: boolean): ApproveGate {
  if (!github || github.state !== "OPEN") return { visible: false, enabled: false, reason: null };
  if (github.is_authored_by_me) {
    return { visible: true, enabled: false, reason: "GitHub does not allow approving your own PR" };
  }
  return { visible: true, enabled: !submitting, reason: null };
}

type CountView = Pick<PageView, "ai" | "files">;

export function displayMenuCounts(snapshot: CountView | null | undefined): AnnotationCounts {
  const ai = snapshot?.ai;
  if (!ai) return annotationCounts(null, null);
  const threads = [
    ...commentThreadsFromDiff(ai.threads, snapshot?.files),
    ...ai.threads.filter((t) => t.kind !== "comment"),
  ];
  return annotationCounts(threads, ai.findings, ai.resolved_findings);
}

export function rightPanelToggleText(page: ReviewPage | null): { label: string; title: string } {
  if (page === "overview") return { label: "Toggle details panel", title: "Details panel (])" };
  return { label: "Toggle findings panel", title: "Findings & risks panel (])" };
}

import type { Ai } from "$lib/pageTypes";
import type { CommentVisibility } from "$lib/commentVisibility";
import type { AgentFilter } from "$lib/aiReviewAgents";
import { panelThreads } from "./commentsPanel";
import { threadsByAuthor } from "./commentsAuthor";
import { scopeToReviewer } from "./findingsPanel";
import { detachedCount } from "./detachedSection";

export interface PanelTabCounts {
  findings: number;
  findingsDetached: number;
  comments: number;
  commentsDetached: number;
}

type CountSource = Pick<Ai, "findings" | "threads" | "detached"> & Partial<Pick<Ai, "resolved_findings" | "agent_summaries">>;

export function panelTabCounts(
  ai: CountSource | null,
  reviewer: AgentFilter,
  visibility: CommentVisibility,
  files?: Parameters<typeof panelThreads>[2],
  author: string | null = null,
): PanelTabCounts {
  return {
    findings: scopeToReviewer(ai, reviewer).open.length,
    findingsDetached: detachedCount(ai, "findings"),
    comments: threadsByAuthor(panelThreads(ai?.threads, visibility, files), author).length,
    commentsDetached: detachedCount(ai, "comments"),
  };
}

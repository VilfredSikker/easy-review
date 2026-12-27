import { COMMENTS_KIND_KEY, loadKindFilter, type KindFilter, type StatusFilter } from "./commentsPanel";
import type { SeverityFilter } from "./findingsPanel";

function initialKind(): KindFilter {
  if (typeof localStorage === "undefined") return "all";
  try {
    return loadKindFilter(localStorage);
  } catch {
    return "all";
  }
}

class RightPanelFilters {
  severity = $state<SeverityFilter>("all");
  kind = $state<KindFilter>(initialKind());
  status = $state<StatusFilter>("all");

  setStatus(status: StatusFilter) {
    this.status = status;
  }

  setKind(kind: KindFilter) {
    this.kind = kind;
    try {
      localStorage.setItem(COMMENTS_KIND_KEY, kind);
    } catch (error) {
      void error;
    }
  }
}

export const rightPanelFilters = new RightPanelFilters();

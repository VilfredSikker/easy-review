import { COMMENTS_KIND_KEY, loadKindFilter, type KindFilter } from "./commentsPanel";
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

  setKind(kind: KindFilter) {
    this.kind = kind;
    try {
      localStorage.setItem(COMMENTS_KIND_KEY, kind);
    } catch {
      /* ignore quota / privacy-mode errors */
    }
  }
}

export const rightPanelFilters = new RightPanelFilters();

import { parseRightPanelTab, RIGHT_PANEL_TAB_KEY, type RightPanelTab } from "$lib/rightPanelTabs";
import { bestEffort } from "./bestEffort";

export type { RightPanelTab } from "$lib/rightPanelTabs";

function loadInitial(): RightPanelTab {
  if (typeof localStorage === "undefined") return "findings";
  try {
    return parseRightPanelTab(localStorage.getItem(RIGHT_PANEL_TAB_KEY));
  } catch {
    return "findings";
  }
}

function persist(v: RightPanelTab) {
  if (typeof localStorage === "undefined") return;
  bestEffort(() => localStorage.setItem(RIGHT_PANEL_TAB_KEY, v));
}

function createRightPanelTabStore() {
  let active = $state<RightPanelTab>(loadInitial());

  return {
    get active() {
      return active;
    },
    set(v: RightPanelTab) {
      active = parseRightPanelTab(v);
      persist(active);
    },
  };
}

export const rightPanelTab = createRightPanelTabStore();

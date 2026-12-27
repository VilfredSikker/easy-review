import { visibleFromCollapsedItem } from "./layoutPanelVisibility";
import { bestEffort } from "./bestEffort";

export const LEFT_COLLAPSED_KEY = "leftPanelCollapsed";
export const TREE_COLLAPSED_KEY = "fileTreeCollapsed";

function loadVisible(key: string): boolean {
  if (typeof localStorage === "undefined") return true;
  try {
    return visibleFromCollapsedItem(localStorage.getItem(key));
  } catch {
    return true;
  }
}

function persistCollapsed(key: string, visible: boolean) {
  if (typeof localStorage === "undefined") return;
  bestEffort(() => localStorage.setItem(key, String(!visible)));
}

function createLayoutPanelsStore() {
  let left = $state(loadVisible(LEFT_COLLAPSED_KEY));
  let tree = $state(loadVisible(TREE_COLLAPSED_KEY));

  return {
    get left() {
      return left;
    },
    get tree() {
      return tree;
    },
    toggle(panel: "left" | "tree") {
      if (panel === "left") {
        left = !left;
        persistCollapsed(LEFT_COLLAPSED_KEY, left);
      } else {
        tree = !tree;
        persistCollapsed(TREE_COLLAPSED_KEY, tree);
      }
    },
  };
}

export const layoutPanels = createLayoutPanelsStore();

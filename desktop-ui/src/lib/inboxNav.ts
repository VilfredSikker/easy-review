import type { MainViewMode } from "./stores/app.svelte";

export function inboxReturnView(before: MainViewMode | null, overviewAvailable: boolean): MainViewMode {
  if (before === "overview" && !overviewAvailable) return "diff";
  if (before && before !== "inbox") return before;
  return overviewAvailable ? "overview" : "diff";
}

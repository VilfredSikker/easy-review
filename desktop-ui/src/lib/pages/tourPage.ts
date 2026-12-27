import { tourDrawable } from "$lib/diffSource";
import type { FeatureFlagsView, PageView } from "$lib/pageTypes";

export type TourPageState = "loading" | "off" | "source" | "empty" | "ready";

export function tourPageState(
  view: Pick<PageView, "mode" | "tour"> | null | undefined,
  features: Pick<FeatureFlagsView, "viewTour"> | null | undefined,
): TourPageState {
  if (features?.viewTour === false) return "off";
  if (!view) return "loading";
  if (!tourDrawable(view)) return "source";
  return view.tour?.available ? "ready" : "empty";
}

export function tourSourceMode(
  view: Pick<PageView, "tour"> | null | undefined,
  prNumber: number | null,
): { mode: "pr_diff"; prNumber: number | null } | { mode: "branch" } {
  return view?.tour?.scope === "pr" ? { mode: "pr_diff", prNumber } : { mode: "branch" };
}

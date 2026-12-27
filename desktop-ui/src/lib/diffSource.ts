import type { PageView } from "./pageTypes";

type Mode = PageView["mode"];

const TOUR_SOURCES: ReadonlySet<Mode> = new Set<Mode>(["branch", "pr"]);

export function diffSourceOf(mode: Mode | undefined, tourScope: string | undefined): Mode {
  if (mode === undefined) return "branch";
  if (mode !== "tour") return mode;
  return tourScope === "pr" ? "pr" : "branch";
}

export function sourceOfView(view: Pick<PageView, "mode" | "tour"> | null | undefined): Mode {
  return diffSourceOf(view?.mode, view?.tour?.scope);
}

export function tourDrawable(view: Pick<PageView, "mode" | "tour"> | null | undefined): boolean {
  return TOUR_SOURCES.has(sourceOfView(view));
}

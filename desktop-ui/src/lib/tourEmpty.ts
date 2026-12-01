import type { OtherBucketSnapshot } from "./types";

export interface TourEmptyCopy {
  title: string;
  body: string;
  switchTo: "pr" | "branch" | null;
  switchLabel: string | null;
}

const VIEW_LABEL = { pr: "PR diff", branch: "Local branch" } as const;

export function tourEmptyCopy(other: OtherBucketSnapshot | null | undefined): TourEmptyCopy {
  const elsewhere = other && other.pillar_count > 0 && !other.tour_shared ? other : null;
  const here = other ? VIEW_LABEL[other.view === "pr" ? "branch" : "pr"] : null;
  const title = here ? `No tour for the ${here} view` : "No tour yet";
  if (!elsewhere) {
    return {
      title,
      body: "A tour splits the change into pillars, the few ideas it is made of, and walks them in reading order. Generate one, or read the Diff.",
      switchTo: null,
      switchLabel: null,
    };
  }
  const there = VIEW_LABEL[elsewhere.view];
  const pillars = `${elsewhere.pillar_count}-pillar`;
  return {
    title,
    body: `The ${pillars} tour was generated from the ${there} view. Generate one here, or switch views.`,
    switchTo: elsewhere.view,
    switchLabel: `Switch to ${there}`,
  };
}

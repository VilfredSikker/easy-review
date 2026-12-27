export type LiveState = "live" | "stale" | "local";

export interface LiveIndicator {
  state: LiveState;
  label: string;
}

export interface LiveInput {
  isPrView: boolean;
  diffStale: { message?: string } | null | undefined;
  branch: string;
}

export function deriveLiveIndicator(input: LiveInput): LiveIndicator {
  if (input.isPrView && input.diffStale) {
    return {
      state: "stale",
      label: input.diffStale.message ? `Stale · ${input.diffStale.message}` : "Stale",
    };
  }
  if (!input.isPrView) return { state: "local", label: "Live · local worktree" };
  return { state: "live", label: input.branch ? `Live · ${input.branch}` : "Live" };
}

// ADR 0030
import { contrastRatio } from "./diffContrast";
import { commitSeriesFor, type AppTheme } from "./themes";
import type { PrInfo } from "./pageTypes";

export function projectMonogram(name: string): string {
  const ch = Array.from(name.trim())[0];
  return ch ? ch.toUpperCase() : "?";
}

const SERIES_LEN = 6;

export function projectColorIndex(name: string): number {
  let h = 0;
  for (const ch of name) h = (h * 31 + (ch.codePointAt(0) ?? 0)) >>> 0;
  return h % SERIES_LEN;
}

export function projectColorVar(name: string): string {
  return `var(--color-commit-${projectColorIndex(name) + 1})`;
}

export function projectTileInk(theme: AppTheme, name: string): string {
  const swatch = commitSeriesFor(theme)[projectColorIndex(name)];
  return contrastRatio("#000000", swatch) >= contrastRatio("#ffffff", swatch) ? "#000000" : "#ffffff";
}

export type PrCiState = "ok" | "fail" | "pend" | null;

export function prCiState(pr: Pick<PrInfo, "checks_state">): PrCiState {
  switch (pr.checks_state) {
    case "PASSING":
      return "ok";
    case "FAILING":
      return "fail";
    case "PENDING":
      return "pend";
    default:
      return null;
  }
}

export function prNeedsMyReview(
  pr: Pick<PrInfo, "state" | "is_draft" | "approved_by_me">,
  inReviewQueue: boolean,
): boolean {
  return inReviewQueue && pr.state === "OPEN" && !pr.is_draft && !pr.approved_by_me;
}

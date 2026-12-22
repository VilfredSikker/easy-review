import type { Disposition } from "$lib/protocol/generated/Disposition";

export const MAX_DISPOSITION_REASON_CHARS = 500;

export interface DispositionChoice {
  kind: Disposition;
  label: string;
  title: string;
}

export const DISPOSITION_CHOICES: readonly DispositionChoice[] = [
  { kind: "fixed", label: "Fixed it", title: "Resolve the finding; it stays listed, dimmed" },
  { kind: "wrong", label: "It's wrong", title: "Remove the finding: the claim does not hold" },
  { kind: "intentional", label: "It's intentional", title: "Remove the finding: the code does this on purpose" },
  { kind: "does_not_matter", label: "Doesn't matter", title: "Remove the finding: true, but not worth changing" },
];

export function dismissCommand(
  disposition: Disposition,
  reason: string,
  remember: boolean,
): "dismiss_finding" | "dismiss_finding_and_remember" {
  return remember && disposition !== "fixed" && reason.trim().length > 0
    ? "dismiss_finding_and_remember"
    : "dismiss_finding";
}

export function dismissArgs(
  findingId: string,
  disposition: Disposition,
  reason: string,
): { findingId: string; disposition: Disposition; reason: string | null } {
  const trimmed = reason.trim();
  return { findingId, disposition, reason: trimmed.length > 0 ? trimmed : null };
}

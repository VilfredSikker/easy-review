import type { StackSnapshot } from "./types";

export interface StackRow {
  branch: string;
  pr_ref: string;
  state: string;
  is_current: boolean;
  selectable: boolean;
  pr_number: number | null;
  needs_rebase: boolean;
}

export function stackRows(stack: StackSnapshot | null | undefined): StackRow[] {
  if (!stack || stack.layers.length === 0) return [];

  const rows: StackRow[] = stack.layers.map((layer) => ({
    branch: layer.branch,
    pr_ref: layer.pr_number === null ? "" : `#${layer.pr_number}`,
    state: layer.state,
    is_current: layer.is_current,
    selectable: layer.enabled && layer.pr_number !== null && !layer.is_current,
    pr_number: layer.pr_number,
    needs_rebase: layer.needs_rebase,
  }));

  if (stack.trunk && !rows.some((row) => row.branch === stack.trunk)) {
    rows.push({
      branch: stack.trunk,
      pr_ref: "",
      state: "trunk",
      is_current: false,
      selectable: false,
      pr_number: null,
      needs_rebase: false,
    });
  }

  return rows;
}

export function stackBadge(stack: StackSnapshot | null | undefined): string | null {
  if (!stack || stack.position === null || stack.size === 0) return null;
  return `${stack.position} / ${stack.size}`;
}

export function stackSummary(stack: StackSnapshot | null | undefined): string | null {
  if (!stack) return null;
  if (stack.loading) return "Reading…";
  return stackBadge(stack) ?? "Stack";
}

export function stackTitle(stack: StackSnapshot | null | undefined): string {
  if (!stack) return "Stacked PRs";
  if (stack.unavailable) return `Stacked PRs — ${stack.unavailable}`;
  const badge = stackBadge(stack);
  if (!badge) return "Stacked PRs";
  const current = stack.layers.find((layer) => layer.is_current);
  return current
    ? `Stack layer ${badge} — viewing ${current.branch}`
    : `Stack layer ${badge}`;
}

export function stackUnknown(stack: StackSnapshot | null | undefined): boolean {
  return !stack || (stack.unavailable === null && stack.layers.length === 0);
}

export function shouldShowStackControl(stack: StackSnapshot | null | undefined): boolean {
  if (!stack) return false;
  if (stack.unavailable) return stack.retryable;
  if (stack.layers.length > 0) return true;
  return stack.loading || stack.likely_stacked === true;
}

export function selectablePrNumber(row: StackRow): number | null {
  return row.selectable ? row.pr_number : null;
}

export function stackRowTitle(row: StackRow): string {
  if (row.selectable && row.pr_number !== null) {
    return `Review PR #${row.pr_number} (${row.branch})`;
  }
  if (row.is_current) return "Currently viewing";
  if (row.state === "trunk") return "Trunk the stack is based on";
  return "No PR yet";
}

import type { PrInfo } from "./pageTypes";

export type StackedPrRow = { pr: PrInfo; depth: number };

const TRUNK_BRANCHES = new Set(["main", "master", "develop", "dev"]);

export function orderPrsByStack(prs: PrInfo[]): StackedPrRow[] {
  const byHead = new Map<string, PrInfo>();
  for (const pr of prs) {
    if (pr.head_ref && !TRUNK_BRANCHES.has(pr.head_ref) && !byHead.has(pr.head_ref)) {
      byHead.set(pr.head_ref, pr);
    }
  }
  const parentOf = (pr: PrInfo): PrInfo | undefined => {
    const parent = pr.base_ref ? byHead.get(pr.base_ref) : undefined;
    return parent && parent.number !== pr.number ? parent : undefined;
  };
  const children = new Map<number, PrInfo[]>();
  for (const pr of prs) {
    const parent = parentOf(pr);
    if (!parent) continue;
    const list = children.get(parent.number) ?? [];
    list.push(pr);
    children.set(parent.number, list);
  }

  const rows: StackedPrRow[] = [];
  const seen = new Set<number>();
  const visit = (pr: PrInfo, depth: number) => {
    if (seen.has(pr.number)) return;
    seen.add(pr.number);
    rows.push({ pr, depth });
    for (const child of children.get(pr.number) ?? []) visit(child, depth + 1);
  };
  for (const pr of prs) {
    if (!parentOf(pr)) visit(pr, 0);
  }
  for (const pr of prs) visit(pr, 0);
  return rows;
}

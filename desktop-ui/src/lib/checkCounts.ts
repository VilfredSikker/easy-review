import type { CheckSummary } from "$lib/pageTypes";

export interface CheckCounts {
  pass: number;
  fail: number;
  pending: number;
  total: number;
}

export function countChecks(checks: CheckSummary[]): CheckCounts {
  let pass = 0;
  let fail = 0;
  let pending = 0;
  for (const c of checks) {
    if (c.status === "PENDING") pending += 1;
    else if (c.conclusion === "SUCCESS" || c.conclusion === "pass") pass += 1;
    else if (c.conclusion === "FAILURE" || c.conclusion === "fail") fail += 1;
  }
  return { pass, fail, pending, total: checks.length };
}

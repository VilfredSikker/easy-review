import type { FindingFix } from "$lib/protocol/generated/FindingFix";

function codeLines(code: string): string[] {
  const text = code.endsWith("\n") ? code.slice(0, -1) : code;
  return text.split("\n").map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
}

export function fixLines(fix: FindingFix): { removed: string[]; added: string[] } {
  return {
    removed: codeLines(fix.existing_code),
    added: fix.improved_code === "" ? [] : codeLines(fix.improved_code),
  };
}

export function sentPromoteBody(body: string, initial: string): string | null {
  return body === initial ? null : body;
}

export interface PromoteSeed {
  sourceId: string;
  body: string;
}

export function reseededPromoteBody(draft: string, seeded: PromoteSeed, incoming: PromoteSeed): string {
  return incoming.sourceId !== seeded.sourceId || draft === seeded.body ? incoming.body : draft;
}

export const FIX_APPLIED_NOTICE = "Fix applied; the finding is marked fixed";

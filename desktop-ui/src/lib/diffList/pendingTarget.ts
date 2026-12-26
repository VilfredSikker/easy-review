import type { TabKey } from "$lib/protocol/generated/TabKey";

export interface PendingPillar {
  tab: TabKey;
  id: string;
}

export interface PendingFile {
  tab: TabKey;
  path: string;
}

export interface PendingModel {
  pillarStartRow: ReadonlyMap<string, number>;
  fileStartRow: ReadonlyMap<string, number>;
}

export interface PendingInput {
  pillar: PendingPillar | null;
  file: PendingFile | null;
  shownTab: TabKey | null;
  pillarsKnown: boolean;
  model: PendingModel;
}

export type PendingStep =
  | { kind: "none" }
  | { kind: "hold"; target: PendingPillar | PendingFile; row: number }
  | { kind: "drop"; target: PendingPillar | PendingFile };

export function pendingStep({ pillar, file, shownTab, pillarsKnown, model }: PendingInput): PendingStep {
  const target = pillar ?? file;
  if (target === null || target.tab !== shownTab || model.fileStartRow.size === 0) return { kind: "none" };
  if ("id" in target && !pillarsKnown) return { kind: "none" };
  const row = "id" in target ? model.pillarStartRow.get(target.id) : model.fileStartRow.get(target.path);
  return row === undefined ? { kind: "drop", target } : { kind: "hold", target, row };
}

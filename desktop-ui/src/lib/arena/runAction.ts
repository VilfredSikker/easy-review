import type { ArenaRunView } from "$lib/types/arena";
import { isSeededRunFromSnapshot } from "./runKind";

export type RunActionResult<T> = { kind: "performed"; value: T } | { kind: "readOnlyVerification" };

export async function performUnlessSeeded<T>(
  snap: ArenaRunView,
  action: () => Promise<T>,
): Promise<RunActionResult<T>> {
  if (isSeededRunFromSnapshot(snap)) return { kind: "readOnlyVerification" };
  return { kind: "performed", value: await action() };
}

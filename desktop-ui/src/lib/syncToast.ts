import { reviewedClearedBySync, shortOid } from "./shellBanners";
import type { AppSnapshot } from "./types";

export type SyncReply = AppSnapshot & { reviewed_cleared?: number };

type Before = Pick<AppSnapshot, "files" | "diff_stale"> | null;

export function syncToastMessage(before: Before, after: Pick<SyncReply, "files" | "reviewed_cleared">): string {
  const target = before?.diff_stale?.latest_oid ?? null;
  const landed = target ? `Synced to ${shortOid(target)}` : "Diff refreshed";
  const cleared = after.reviewed_cleared ?? reviewedClearedBySync(before?.files ?? [], after.files);
  if (cleared <= 0) return landed;
  return `${landed} · Reviewed cleared on ${cleared} changed file${cleared === 1 ? "" : "s"}`;
}

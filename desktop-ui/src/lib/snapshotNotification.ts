import type { NotificationSnapshot } from "./types";

export function shouldShowNotification(
  next: NotificationSnapshot | null,
  lastShown: NotificationSnapshot | null,
): boolean {
  if (next === null) return false;
  return next.seq !== lastShown?.seq;
}

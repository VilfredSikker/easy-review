import { profileEnabled } from "$lib/profileLog";

export function profileStart(): number | null {
  return profileEnabled() ? performance.now() : null;
}

export function elapsedMs(t0: number): number {
  return Math.round((performance.now() - t0) * 100) / 100;
}

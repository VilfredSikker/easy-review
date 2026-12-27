import { bestEffort } from "./bestEffort";

export const HIDE_REVIEWED_KEY = "er.hideReviewed";
export const LINE_NUMBERS_KEY = "er.lineNumbers";
export const MARK_LINES_KEY = "er.markLines";

export function loadFlag(key: string, fallback: boolean): boolean {
  try {
    const v = globalThis.localStorage?.getItem(key);
    if (v === "1") return true;
    if (v === "0") return false;
  } catch {
    return fallback;
  }
  return fallback;
}

export function saveFlag(key: string, value: boolean): void {
  bestEffort(() => globalThis.localStorage?.setItem(key, value ? "1" : "0"));
}

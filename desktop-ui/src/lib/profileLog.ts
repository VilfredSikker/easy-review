import { devLogEnabled, GROUP_PROFILE, isDevLogInitialized } from "$lib/dev/log";
import { perfState, recordMark } from "$lib/perf/recorder";

const STORAGE_KEY = "erProfilePoll";

const lastByKind = new Map<string, number>();
let requested: boolean | null = null;

function buildSwitch(): boolean {
  return import.meta.env.VITE_ER_DESKTOP_PROFILE_POLL === "1";
}

function readSwitch(): boolean {
  let stored: string | null | undefined;
  try {
    stored = globalThis.localStorage?.getItem(STORAGE_KEY);
  } catch {
    return buildSwitch();
  }
  if (stored === "0") return false;
  if (stored === "1") return true;
  return buildSwitch();
}

export function profileRequested(): boolean {
  if (requested === null) requested = readSwitch();
  return requested;
}

export function refreshProfileSwitch(): void {
  requested = null;
}

export function setProfileSwitch(on: boolean): boolean {
  try {
    globalThis.localStorage?.setItem(STORAGE_KEY, on ? "1" : "0");
    return true;
  } catch {
    return false;
  }
}

function profileGroupEnabled(): boolean {
  const fromEnv = import.meta.env.VITE_ER_LOG as string | undefined;
  if (fromEnv?.trim()) {
    const parts = fromEnv
      .split(",")
      .map((p) => p.trim().toLowerCase())
      .filter(Boolean);
    if (parts.length === 0 || parts.some((p) => p === "all" || p === "*")) {
      return true;
    }
    return parts.includes(GROUP_PROFILE);
  }
  if (!isDevLogInitialized()) return false;
  return devLogEnabled(GROUP_PROFILE);
}

function consoleAllowed(): boolean {
  return !import.meta.env.DEV || profileGroupEnabled();
}

export function profileEnabled(): boolean {
  return profileRequested() && consoleAllowed();
}

function sinceLastMs(kind: string, now: number): number {
  const prev = lastByKind.get(kind);
  lastByKind.set(kind, now);
  return prev === undefined ? 0 : Math.round(now - prev);
}

function durationField(fields: Record<string, string | number | boolean>): number | null {
  return typeof fields.ms === "number" ? fields.ms : null;
}

export function profileLog(kind: string, fields: Record<string, string | number | boolean>): void {
  if (!profileRequested()) return;
  const now = performance.now();
  recordMark(kind, durationField(fields), now);
  if (!consoleAllowed()) return;
  const payload = {
    kind,
    ts_ms: Math.round(performance.timeOrigin + now),
    since_last_ms: sinceLastMs(kind, now),
    ...fields,
  };
  console.info("[er-profile]", payload);
}

export function profileLogRateLimited(
  kind: string,
  fields: Record<string, string | number | boolean>,
  maxPerSec = 10,
): void {
  if (!profileRequested()) return;
  if (!perfState.limiter.allow(`profile:${kind}`, maxPerSec)) {
    recordMark(kind, durationField(fields));
    return;
  }
  profileLog(kind, fields);
}

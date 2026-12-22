// Pure helpers used by the browser-view store. Kept out of the `.svelte.ts`
// runtime so they are importable from Bun-driven unit tests.

import { invoke } from "@tauri-apps/api/core";

export const DEFAULT_DEV_URL = "http://localhost:5173";
export const BLANK_BROWSER_URL = "about:blank";

export function fromProxyUrl(url: string): string {
  if (url.startsWith("erps://")) return `https://${url.slice("erps://".length)}`;
  if (url.startsWith("erp://")) return `http://${url.slice("erp://".length)}`;
  return url;
}

function normalizeHashPath(hash: string): string | null {
  if (!hash || hash === "#") return null;
  const m = hash.match(/^#\/(.*)$/);
  if (!m) return null;
  const rest = m[1] ?? "";
  return rest ? `/${rest}` : "/";
}

/**
 * Canonical page identity for persisted UI annotations. Uses origin + path,
 * plus hash-router paths when the hash looks like a route (#/, #/dashboard).
 */
export function pageKey(url: string): string {
  const real = fromProxyUrl(url);
  try {
    const u = new URL(/^[a-z]+:\/\//i.test(real) ? real : `http://${real}`);
    const pathname = u.pathname || "/";
    let key = `${u.protocol.toLowerCase()}//${u.host.toLowerCase()}${pathname}`;
    const hashPath = normalizeHashPath(u.hash);
    if (hashPath) key += hashPath;
    return key;
  } catch {
    return urlPath(real);
  }
}

function legacyHashMatch(stored: string, current: string): boolean {
  try {
    const u = new URL(/^[a-z]+:\/\//i.test(current) ? current : `http://${current}`);
    if (!u.hash) return false;
    const withHash = pageKey(current) + normalizeHashPath(u.hash);
    return stored === withHash || stored === u.href || stored === fromProxyUrl(u.href);
  } catch {
    return false;
  }
}

/** Compatibility for annotations saved before page keys included origin or hash routes. */
export function annotationMatchesPage(annotationUrl: string, currentUrl: string): boolean {
  const saved = fromProxyUrl(annotationUrl);
  return (
    saved === pageKey(currentUrl) ||
    saved === urlPath(currentUrl) ||
    legacyHashMatch(saved, currentUrl)
  );
}

/**
 * Best-effort default dev-server URL. Asks the backend to inspect the project's
 * `package.json` (scripts.dev / scripts.start) and infer the dev port. Returns
 * the Vite default when the backend yields no answer, or when `invoke` is
 * unavailable (e.g. unit tests, web preview).
 */
export async function defaultDevUrl(repoRoot?: string): Promise<string> {
  if (!repoRoot) return DEFAULT_DEV_URL;
  try {
    const detected: unknown = await invoke("detect_dev_url", { repoRoot });
    // Anything but a non-empty string (null, or a test's module-wide `invoke`
    // mock leaking in from another file) falls back.
    return typeof detected === "string" && detected !== "" ? detected : DEFAULT_DEV_URL;
  } catch {
    // Backend not reachable (test/storybook environment) — fall back.
    return DEFAULT_DEV_URL;
  }
}

/**
 * Strip query + hash from a URL, returning just the path. Kept for display and
 * legacy annotation compatibility; new annotation storage should use pageKey().
 */
export function urlPath(url: string): string {
  try {
    const u = new URL(url);
    return u.pathname || "/";
  } catch {
    const q = url.indexOf("?");
    const h = url.indexOf("#");
    const candidates = [q, h].filter((i) => i >= 0);
    if (candidates.length === 0) return url;
    const cut = Math.min(...candidates);
    return url.slice(0, cut);
  }
}

export function splitAddress(address: string): { host: string; rest: string } {
  const text = address.trim();
  const m = text.match(/^([a-z][a-z0-9+.-]*:\/\/)?([^/?#]*)(.*)$/i);
  if (!m || !m[2]) return { host: text, rest: "" };
  return { host: m[2], rest: m[3] ?? "" };
}

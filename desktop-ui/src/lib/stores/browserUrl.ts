// ADR 0181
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

export function annotationMatchesPage(annotationUrl: string, currentUrl: string): boolean {
  const saved = fromProxyUrl(annotationUrl);
  return (
    saved === pageKey(currentUrl) ||
    saved === urlPath(currentUrl) ||
    legacyHashMatch(saved, currentUrl)
  );
}

export async function defaultDevUrl(repoRoot?: string): Promise<string> {
  if (!repoRoot) return DEFAULT_DEV_URL;
  try {
    const detected: unknown = await invoke("detect_dev_url", { repoRoot });
    return typeof detected === "string" && detected !== "" ? detected : DEFAULT_DEV_URL;
  } catch {
    return DEFAULT_DEV_URL;
  }
}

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

import { invoke } from "@tauri-apps/api/core";

export const DEFAULT_DEV_URL = "http://localhost:5173";
export const BLANK_BROWSER_URL = "about:blank";

export function toProxyUrl(url: string): string {
  if (!url.trim()) return BLANK_BROWSER_URL;
  if (url === BLANK_BROWSER_URL) return url;
  if (url.startsWith("erp://") || url.startsWith("erps://")) return url;
  if (url.startsWith("data:")) return url;
  try {
    const u = new URL(/^https?:\/\//i.test(url) ? url : `http://${url}`);
    if (u.protocol === "https:") {
      return `erps://${u.host}${u.pathname}${u.search}${u.hash}`;
    }
    if (u.protocol === "http:") {
      return `erp://${u.host}${u.pathname}${u.search}${u.hash}`;
    }
    return url;
  } catch {
    return url;
  }
}

export function fromProxyUrl(url: string): string {
  if (url.startsWith("erps://")) return `https://${url.slice("erps://".length)}`;
  if (url.startsWith("erp://")) return `http://${url.slice("erp://".length)}`;
  return url;
}

export function canonicalizeBrowserUrl(url: string): string {
  if (!url) return "";
  if (url === BLANK_BROWSER_URL) return BLANK_BROWSER_URL;
  const real = fromProxyUrl(url);
  try {
    const u = new URL(/^[a-z]+:\/\//i.test(real) ? real : `http://${real}`);
    const pathname = u.pathname === "" ? "/" : u.pathname;
    return `${u.protocol.toLowerCase()}//${u.host.toLowerCase()}${pathname}${u.search}`;
  } catch {
    return real.toLowerCase();
  }
}

export function sameBrowserUrl(a: string, b: string): boolean {
  return canonicalizeBrowserUrl(a) === canonicalizeBrowserUrl(b);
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
  return (
    annotationUrl === pageKey(currentUrl) ||
    annotationUrl === urlPath(currentUrl) ||
    legacyHashMatch(annotationUrl, currentUrl)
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

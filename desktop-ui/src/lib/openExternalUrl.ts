import { invoke } from "@tauri-apps/api/core";

export async function openExternalUrl(url: string): Promise<void> {
  const trimmed = url.trim();
  if (!trimmed) return;
  try {
    await invoke<void>("open_url_in_browser", { url: trimmed });
  } catch {
    window.open(trimmed, "_blank", "noopener,noreferrer");
  }
}

export function isExternalHttpUrl(href: string | null | undefined): boolean {
  if (!href) return false;
  try {
    const u = new URL(href, window.location.href);
    return u.protocol === "http:" || u.protocol === "https:";
  } catch {
    return false;
  }
}

export function onExternalLinkClick(e: MouseEvent): void {
  if (e.defaultPrevented || e.button !== 0) return;
  const anchor = (e.target as HTMLElement | null)?.closest?.("a[href]");
  if (!anchor || !(anchor instanceof HTMLAnchorElement)) return;
  const href = anchor.getAttribute("href");
  if (!href || !isExternalHttpUrl(href)) return;
  e.preventDefault();
  e.stopPropagation();
  void openExternalUrl(href);
}

export function installExternalLinkGuard(): () => void {
  document.addEventListener("click", onExternalLinkClick, true);
  return () => document.removeEventListener("click", onExternalLinkClick, true);
}

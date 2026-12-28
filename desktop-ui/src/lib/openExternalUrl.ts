import { invoke, isTauri } from "@tauri-apps/api/core";
import { asErError } from "$lib/protocol/client";

async function toastOpenFailure(message: string): Promise<void> {
  const { app } = await import("$lib/stores/app.svelte");
  app.showToast("error", message);
}

export async function openExternalUrl(url: string, reportFailure = toastOpenFailure): Promise<void> {
  const trimmed = url.trim();
  if (!trimmed) return;
  if (!isTauri()) {
    window.open(trimmed, "_blank", "noopener,noreferrer");
    return;
  }
  try {
    await invoke<void>("open_url_in_browser", { url: trimmed });
  } catch (e) {
    await reportFailure(`Could not open the link: ${asErError(e).message}`);
  }
}

export function isExternalHttpUrl(href: string | null | undefined): boolean {
  if (!href) return false;
  try {
    const u = new URL(href);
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

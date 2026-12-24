import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { TabKey } from "$lib/protocol/generated/TabKey";

export const BROWSER_MESSAGE_EVENT = "browser://message";

export interface BrowserMenuState {
  tipsOn: boolean;
  canClearPage: boolean;
  canClearAll: boolean;
  canCopyPage: boolean;
  canCopyAll: boolean;
  canCopyLink: boolean;
  confirmClearPage: boolean;
  confirmClearAll: boolean;
}

export async function browserMenu(
  x: number,
  y: number,
  state: BrowserMenuState,
  onPick: (action: string) => void,
): Promise<void> {
  const channel = new Channel<string>();
  channel.onmessage = onPick;
  await invoke("browser_menu", { x, y, state, onPick: channel });
}

export async function listenBrowserMessages(
  handler: (payload: Record<string, unknown>) => void,
): Promise<UnlistenFn> {
  return listen<Record<string, unknown>>(BROWSER_MESSAGE_EVENT, (event) => {
    if (event.payload && typeof event.payload === "object") {
      handler(event.payload);
    }
  });
}

export async function browserAttach(url: string, tab: TabKey): Promise<void> {
  await invoke("browser_attach", { url, tab });
}

export interface PaneRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Presented {
  pagesPreserved: boolean;
}

let presentSeq = 0;

export async function browserPresent(tab: TabKey, bounds: PaneRect | null): Promise<Presented> {
  presentSeq += 1;
  return invoke<Presented>("browser_present", { tab, bounds, seq: presentSeq });
}

export interface LeaseGrant {
  lease: number;
  pagesPreserved: boolean;
}

export async function browserLeaseAcquire(): Promise<LeaseGrant> {
  return invoke<LeaseGrant>("browser_lease_acquire");
}

export async function browserLeaseRelease(lease: number): Promise<void> {
  await invoke("browser_lease_release", { lease });
}

export async function browserClose(tab: TabKey): Promise<void> {
  await invoke("browser_close", { tab });
}

export async function browserNavigate(url: string, tab: TabKey): Promise<void> {
  await invoke("browser_navigate", { url, tab });
}

export async function browserSendToPage(
  payload: Record<string, unknown>,
  tab: TabKey,
  page?: string,
): Promise<boolean> {
  return invoke<boolean>("browser_send_to_page", { payload, tab, page });
}

export async function browserSetAnnotateMode(active: boolean, tab: TabKey): Promise<void> {
  await invoke("browser_set_annotate_mode", { active, tab });
}

export async function browserReload(tab: TabKey): Promise<void> {
  await invoke("browser_reload", { tab });
}

export async function browserBack(tab: TabKey): Promise<void> {
  await invoke("browser_back", { tab });
}

export async function browserForward(tab: TabKey): Promise<void> {
  await invoke("browser_forward", { tab });
}

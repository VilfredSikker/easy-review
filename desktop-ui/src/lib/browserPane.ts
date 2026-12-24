import { asErError, isInvalid, isNotFound } from "$lib/protocol/client";
import type { BrowserNav } from "$lib/protocol/generated/BrowserNav";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import { BLANK_BROWSER_URL } from "$lib/stores/browserUrl";

export type PaneStep = "hide" | "none" | "open" | "blank";

export function paneStep(
  visible: boolean,
  tab: TabKey | null,
  openedTab: TabKey | null,
  url: string,
): PaneStep {
  if (!visible) return "hide";
  if (tab === null || openedTab === tab) return "none";
  const trimmed = url.trim();
  return trimmed && trimmed !== BLANK_BROWSER_URL ? "open" : "blank";
}

export interface PaneFailure {
  tab: TabKey;
  url: string;
  navigate: boolean;
  message: string;
}

export type PaneOutcome =
  | { kind: "gone" }
  | { kind: "invalid"; message: string }
  | { kind: "failed"; failure: PaneFailure };

export function paneOutcome(err: unknown, tab: TabKey, url: string, navigate: boolean): PaneOutcome {
  if (isNotFound(err)) return { kind: "gone" };
  const message = asErError(err).message;
  if (isInvalid(err)) return { kind: "invalid", message };
  return { kind: "failed", failure: { tab, url, navigate, message } };
}

export function failureFor(failure: PaneFailure | null, tab: TabKey | null): PaneFailure | null {
  return failure !== null && failure.tab === tab ? failure : null;
}

export const POPUP_NOTICE_MS = 4000;

export function popupNoticeKey(tab: TabKey | null, hasPage: boolean, nav: BrowserNav): string | null {
  if (tab === null || !hasPage || nav.opened_externally === null) return null;
  return `${tab}|${nav.generation}|${nav.navigation}|${nav.opened_externally}`;
}

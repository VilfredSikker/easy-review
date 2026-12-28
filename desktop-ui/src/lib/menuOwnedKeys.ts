type KeyFields = Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey"> & Partial<Pick<KeyboardEvent, "shiftKey">>;

export type AppShortcutAction = "browser-cycle" | "browser-fullscreen" | "export-review";

export function appMenuShortcut(e: KeyFields): AppShortcutAction | null {
  if (e.altKey || e.ctrlKey || !e.metaKey) return null;
  const key = e.key.toLowerCase();
  if (key === "b") return e.shiftKey ? "browser-fullscreen" : "browser-cycle";
  if (key === "e" && e.shiftKey) return "export-review";
  return null;
}

export function isMenuOwnedKey(e: KeyFields): boolean {
  if (e.altKey) return false;
  if (e.key === "Tab") return e.ctrlKey && !e.metaKey;
  if (appMenuShortcut(e) !== null) return true;
  return e.metaKey && !e.ctrlKey && (e.key === "w" || e.key === "W");
}

export function isAppShortcutAction(action: string): action is AppShortcutAction {
  return action === "browser-cycle" || action === "browser-fullscreen" || action === "export-review";
}

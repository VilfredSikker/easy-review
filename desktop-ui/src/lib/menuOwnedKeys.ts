type KeyFields = Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey">;

export function isMenuOwnedKey(e: KeyFields): boolean {
  if (e.altKey) return false;
  if (e.key === "Tab") return e.ctrlKey && !e.metaKey;
  return e.metaKey && !e.ctrlKey && (e.key === "w" || e.key === "W");
}

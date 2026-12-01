
const KEY = "er.overview.sections";

function load(): Record<string, boolean> {
  try {
    const raw = localStorage.getItem(KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : {};
    return parsed && typeof parsed === "object" ? (parsed as Record<string, boolean>) : {};
  } catch {
    return {};
  }
}

let state = $state<Record<string, boolean>>(load());

function set(key: string, open: boolean) {
  state = { ...state, [key]: open };
  try {
    localStorage.setItem(KEY, JSON.stringify(state));
  } catch {
    // Not remembered this time; the section still toggles.
  }
}

export const overviewCollapse = {
  isOpen(key: string, defaultOpen = true): boolean {
    return state[key] ?? defaultOpen;
  },
  toggle(key: string, defaultOpen = true) {
    set(key, !(state[key] ?? defaultOpen));
  },
  open(key: string) {
    if (state[key] !== true) set(key, true);
  },
};

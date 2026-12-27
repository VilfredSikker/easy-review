const STORAGE_KEY = "terminalOpen";

function loadInitial(): boolean {
  if (typeof localStorage === "undefined") return false;
  try {
    return localStorage.getItem(STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

function persist(v: boolean) {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(STORAGE_KEY, v ? "1" : "0");
  } catch {
    /* ignore quota / privacy-mode errors */
  }
}

function createTerminalStore() {
  let open = $state(loadInitial());
  let everOpened = $state(loadInitial());

  return {
    get open() {
      return open;
    },
    get everOpened() {
      return everOpened;
    },
    set open(v: boolean) {
      open = v;
      if (v) everOpened = true;
      persist(v);
    },
    toggle() {
      open = !open;
      if (open) everOpened = true;
      persist(open);
    },
  };
}

export const terminal = createTerminalStore();

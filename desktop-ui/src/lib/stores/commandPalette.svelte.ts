export type CommandPaletteMenu =
  | "menu-actions"
  | "menu-navigate"
  | "menu-view"
  | "menu-ai"
  | "menu-pr"
  | "menu-files";

export type CommandPaletteView = "root" | "ai-providers" | CommandPaletteMenu;

function createCommandPaletteStore() {
  let open = $state(false);
  let pendingView = $state<CommandPaletteView>("root");

  return {
    get open() {
      return open;
    },
    get pendingView() {
      return pendingView;
    },
    toggle() {
      if (open) {
        this.close();
      } else {
        this.show();
      }
    },
    show() {
      pendingView = "root";
      open = true;
    },
    showAiProviders() {
      pendingView = "ai-providers";
      open = true;
    },
    showMenu(menu: CommandPaletteMenu) {
      pendingView = menu;
      open = true;
    },
    consumePendingView(): CommandPaletteView {
      const view = pendingView;
      pendingView = "root";
      return view;
    },
    close() {
      open = false;
      pendingView = "root";
    },
  };
}

export const commandPalette = createCommandPaletteStore();

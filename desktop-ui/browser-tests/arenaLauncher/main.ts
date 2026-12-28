import "../../src/app.css";

type Args = Record<string, unknown>;

Object.assign(window, {
  __TAURI_INTERNALS__: {
    transformCallback() {
      return 0;
    },
    unregisterCallback() {},
    async invoke(cmd: string, args: Args) {
      if (cmd === "plugin:event|listen") return args.handler;
      if (cmd === "er_fetch" || cmd === "er_versions") return [];
      if (cmd === "er_send") return { changed: [], created: null };
      if (cmd === "browser_lease_acquire") return { lease: 1, pagesPreserved: true };
      return null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
});

const { mountLauncher } = await import("./launcher.svelte");
const root = document.getElementById("app");
if (!root) throw new Error("no #app");
Object.assign(window, mountLauncher(root), { harnessReady: true });

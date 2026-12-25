type Args = Record<string, unknown>;

const calls: { cmd: string; args: Args }[] = [];
const project = (id: string, remote: string | null) => ({
  id,
  name: id,
  rootPath: `/work/northwind/${id}`,
  remote,
  remoteOnly: false,
  autoTriageMaxDiffKb: 0,
  reviewIgnoreGlobs: [],
});
const resources: Record<string, unknown> = {
  tabs: { kind: "tabs", tabs: [], active: null },
  projects: { kind: "projects", projects: [project("ledger", "northwind/ledger"), project("scratch", null)] },
};
let nextId = 1;

Object.assign(window, {
  calls,
  __TAURI_INTERNALS__: {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => nextId++,
    unregisterCallback: () => {},
    convertFileSrc: (path: string) => path,
    async invoke(cmd: string, args: Args) {
      calls.push({ cmd, args });
      const keys = (args?.keys ?? []) as { kind: string }[];
      if (cmd === "er_fetch") {
        return keys.filter((key) => key.kind in resources).map((key) => ({ key, version: 1, value: resources[key.kind] }));
      }
      if (cmd === "er_versions") return keys.map(() => 1);
      if (cmd === "er_send") return { changed: [], created: null };
      if (cmd === "plugin:event|listen") return nextId++;
      return null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
});

await import("$lib/stores/projectsResource.svelte");
const [{ mount }, { default: App }] = await Promise.all([import("svelte"), import("../../src/App.svelte")]);
await import("../../src/app.css");
const target = document.getElementById("app");
if (!target) throw new Error("index.html is missing the #app mount point");
mount(App, { target });
Object.assign(window, { harnessReady: true });

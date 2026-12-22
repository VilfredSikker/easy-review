type Handler = (event: { event: string; id: number; payload: unknown }) => void;
type Args = Record<string, unknown>;

const callbacks = new Map<number, Handler>();
const listeners = new Map<string, number[]>();
const shells = new Map<string, { cwd: string; typed: string }>();
const calls: { cmd: string; args: Args }[] = [];
const row = (key: number, repo_root: string) => ({
  key, kind: "branch", label: "t", repo_root, branch: "b", pr_number: null, remote: null, live_branch: null, change_token: "x",
});
let tabs = { kind: "tabs", tabs: [row(10, "/a"), row(11, "/b")], active: 10 };
let version = 1;
let nextId = 1;

const emit = (event: string, payload: unknown) => {
  for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id: 0, payload });
};

function shellCall(cmd: string, args: Args) {
  const id = args.sessionId as string;
  if (cmd === "terminal_spawn" && !shells.has(id)) shells.set(id, { cwd: args.cwd as string, typed: "" });
  const shell = shells.get(id);
  if (cmd === "terminal_write" && shell) shell.typed += new TextDecoder().decode(new Uint8Array(args.bytes as number[]));
  return null;
}

Object.assign(window, {
  __TAURI_INTERNALS__: {
    transformCallback(cb: Handler) {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback(id: number) {
      callbacks.delete(id);
    },
    async invoke(cmd: string, args: Args) {
      if (cmd === "plugin:event|listen") {
        const event = args.event as string;
        listeners.set(event, [...(listeners.get(event) ?? []), args.handler as number]);
        return args.handler;
      }
      if (cmd.startsWith("terminal_")) {
        calls.push({ cmd, args });
        return shellCall(cmd, args);
      }
      const keys = (args?.keys ?? []) as { kind: string }[];
      if (cmd === "er_fetch") {
        return keys.filter((key) => key.kind === "tabs").map((key) => ({ key, version, value: tabs }));
      }
      if (cmd === "er_versions") return keys.map(() => version);
      return null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: {
    unregisterListener(event: string, id: number) {
      listeners.set(event, (listeners.get(event) ?? []).filter((held) => held !== id));
    },
  },
});

const [{ mount }, { default: Terminal }, { resources }, { tabsResource }, { pageView }] = await Promise.all([
  import("svelte"),
  import("$lib/components/Terminal.svelte"),
  import("$lib/stores/resourceStore"),
  import("$lib/stores/tabsResource.svelte"),
  import("$lib/stores/pageView.svelte"),
]);
pageView.overlay((view) => ({ ...view, branch: "a;touch$IFS|x" }));
await resources.start();
const target = document.getElementById("app");
if (!target) throw new Error("no #app");
mount(Terminal, {
  target,
  props: {
    get cwd() {
      return tabsResource.tabs[tabsResource.active]?.repo_root ?? "";
    },
    visible: true,
  },
});

Object.assign(window, {
  calls,
  shells: () => Object.fromEntries(shells),
  output: (session_id: string, bytes: number[]) => emit("terminal-output", { session_id, bytes }),
  setTabs(rows: [number, string][], active: number) {
    tabs = { kind: "tabs", tabs: rows.map(([key, root]) => row(key, root)), active };
    version += 1;
    emit("er://resources", [{ key: { kind: "tabs" }, version }]);
  },
  harnessReady: true,
});

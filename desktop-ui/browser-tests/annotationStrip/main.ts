import "../../src/app.css";

type Handler = (event: { event: string; id: number; payload: unknown }) => void;
type Args = Record<string, unknown>;

const callbacks = new Map<number, Handler>();
const calls: { cmd: string; args: Args }[] = [];
const exited: number[] = [];
const cleared: number[] = [];
let nextId = 1;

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
      calls.push({ cmd, args });
      if (cmd === "plugin:event|listen") return args.handler;
      if (cmd === "er_fetch" || cmd === "er_versions") return [];
      if (cmd === "er_send") return { changed: [], created: null };
      return null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
});

const [{ mount }, { default: AnnotationStrip }, { annotationStrip }, { initKeyboard }, { DiffLists }] = await Promise.all([
  import("svelte"),
  import("$lib/components/AnnotationStrip.svelte"),
  import("$lib/stores/annotationStrip.svelte"),
  import("$lib/stores/keyboard"),
  import("$lib/diffList/diffLists.svelte"),
]);

const deps = Reflect.get(annotationStrip, "deps") as Record<string, unknown>;
deps.exitAnnotate = (tab: number) => exited.push(tab);
deps.clearSelection = (tab: number) => cleared.push(tab);
deps.focusShell = async () => {};
deps.mayTakeFocus = () => true;

const TAB = 3;
const locator = { selector: "#email", frame_chain: [], shadow_chain: [], fingerprint: "input||Email" };
const rect = { left: 10, top: 20, width: 200, height: 24 };
const target = { locator, description: 'input "Email"', rect, dom_context: null, limitation: null, viewport: { width: 1000, height: 700 } };
const view = { repo_root: "/work/northwind/ledger", pr_number: null, branch: "main", mode: "branch" };
const draft = { draft: "draft-1", generation: 2, document: 5, view, page: "http://localhost:5173/form.html", target, client_id: "ui-abc-1" };

const lists = new DiffLists();
initKeyboard({ activeDiff: () => lists.activeDiff() });
const root = document.getElementById("app");
if (!root) throw new Error("no #app");
mount(AnnotationStrip, { target: root, props: { tab: TAB, draft, count: 1, isolated: false } });

Object.assign(window, {
  calls,
  exited,
  cleared,
  askReplace: () =>
    annotationStrip.select(
      TAB,
      {
        tab: TAB,
        generation: 2,
        document: 5,
        message: { source: "page", body: { kind: "region_select", v: 1, doc: "2.5", payload: { rect, limitation: null } } },
      },
      { ...target, locator: null, description: null },
      draft,
    ),
  harnessReady: true,
});

type Handler = (event: { event: string; id: number; payload: unknown }) => void;

const callbacks = new Map<number, Handler>();
const listeners = new Map<string, number[]>();
const versions: Record<string, number> = {};
const views: Record<string, unknown> = {
  tabs: {
    kind: "tabs",
    tabs: [{ key: 1, kind: "branch", label: "t", repo_root: "/r", branch: "b", pr_number: null, remote: null, live_branch: null, change_token: "x" }],
    active: 1,
  },
  view: {
    kind: "view",
    browser: { url: "https://example.com/", layout: "split", split_ratio: 0.45, annotate_mode: false, show_tooltips: false, nav: { generation: 1, navigation: 1, document: 1, requested_url: null, committed_url: "https://example.com/", title: null, loading: false, can_go_back: false, can_go_forward: false, failure: null, opened_externally: null, popups_opened: 0 } },
  },
  ui_annotations: {
    kind: "ui_annotations",
    rows: [{
      id: "ann-1", url: "https://example.com/", selector: "button", box_x: 20, box_y: 20, box_w: 100, box_h: 30,
      viewport_w: 1000, viewport_h: 700, text: "hello pin", timestamp: "0", author: "You", screenshot_path: null,
      stale: false, element_context: null, dom_context_json: null,
    }],
  },
};
let nextId = 1;
const page = { delivers: true, sent: [] as Record<string, unknown>[] };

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
    convertFileSrc: (path: string) => path,
    async invoke(cmd: string, args: Record<string, unknown>) {
      if (cmd === "plugin:event|listen") {
        const event = args.event as string;
        listeners.set(event, [...(listeners.get(event) ?? []), args.handler as number]);
        return args.handler;
      }
      if (cmd === "browser_send_to_page") {
        if (page.delivers) page.sent.push(args.payload as Record<string, unknown>);
        return page.delivers;
      }
      const keys = (args?.keys ?? []) as { kind: string }[];
      if (cmd === "er_fetch") {
        return keys
          .filter((key) => key.kind in views)
          .map((key) => ({ key, version: versions[key.kind] ?? 1, value: views[key.kind] }));
      }
      if (cmd === "er_versions") return keys.map((key) => versions[key.kind] ?? 1);
      if (cmd === "er_send") return { changed: [], created: null };
      return null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
});

const [{ mount }, { default: BrowserView }, { resources }, { pageView }, { annotationsOverlay }] = await Promise.all([
  import("svelte"),
  import("$lib/components/BrowserView.svelte"),
  import("$lib/stores/resourceStore"),
  import("$lib/stores/pageView.svelte"),
  import("./overlay"),
]);
pageView.overlay(annotationsOverlay);
const target = document.getElementById("app");
if (!target) throw new Error("no #app");
mount(BrowserView, { target });

Object.assign(window, {
  emitPage(body: unknown, document = 1) {
    const payload = { tab: 1, generation: 1, document, message: { source: "frame", body } };
    for (const id of listeners.get("er://browser-runtime") ?? []) callbacks.get(id)?.({ event: "er://browser-runtime", id: 0, payload });
  },
  page,
  push(kind: string, change: (value: { browser?: { url: string } }) => void = () => {}) {
    versions[kind] = (versions[kind] ?? 1) + 1;
    views[kind] = structuredClone(views[kind]);
    change(views[kind] as { browser?: { url: string } });
    resources.applyChanges([{ key: kind === "tabs" ? { kind } : { kind, tab: 1 }, version: versions[kind] } as never]);
  },
  harnessReady: true,
});

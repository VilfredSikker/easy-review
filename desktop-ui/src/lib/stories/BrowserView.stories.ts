import type { Meta, StoryObj } from "@storybook/svelte";
import BrowserView from "$lib/components/BrowserView.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import { NO_NAV } from "$lib/stores/browserView";
import type { BrowserAnnotationRow } from "$lib/types";
import { diagramPresetsFixture } from "./fixtures";

const SAMPLE_HTML = `data:text/html;charset=utf-8,${encodeURIComponent(`
<!doctype html>
<html><head><title>Sample</title>
<style>
  body { font: 14px system-ui; padding: 24px; color: #222; }
  button { padding: 8px 14px; border: 1px solid #888; border-radius: 6px; background: #fff; cursor: pointer; margin-right: 8px; }
  .card { border: 1px solid #ddd; border-radius: 8px; padding: 16px; margin-top: 16px; }
</style></head>
<body>
  <h1>Demo page</h1>
  <p>Annotate any element by clicking it while annotate-mode is on.</p>
  <button>Primary action</button>
  <button>Secondary</button>
  <div class="card">
    <h3>A card</h3>
    <p>With some body copy that reviewers might call out.</p>
  </div>
</body></html>`)}`;

const meta = {
  title: "Browser/BrowserView",
  component: BrowserView,
  parameters: { layout: "fullscreen", backgrounds: { default: "app" } },
} satisfies Meta<typeof BrowserView>;

export default meta;
type Story = StoryObj<typeof meta>;

function note(id: string, number: number, selector: string, text: string, resolved = true): BrowserAnnotationRow {
  return {
    id,
    number,
    clientId: `ui-${id}`,
    createdAt: "2026-12-24T10:00:00Z",
    author: "You",
    text,
    pageUrl: "/",
    page: { origin: "", path: "/", query: null, hashRoute: null },
    locator: { selector, frameChain: [], shadowChain: [], fingerprint: "" },
    target: { kind: "element", description: null, limitation: null },
    captured: {
      rect: { left: 24, top: 80, width: 120, height: 32 },
      viewportWidth: 1024,
      viewportHeight: 600,
      scrollX: 0,
      scrollY: 0,
      deviceScale: 1,
      zoom: 1,
    },
    domContext: null,
    resolution: { status: resolved ? "resolved" : "missing", currentRect: null },
    image: { status: "none" },
  };
}

function setupAnnotations(items: BrowserAnnotationRow[], annotateMode = false) {
  pageView.current = {
    mode: "branch",
    branch: "demo",
    base: "main",
    input_mode: "normal",
    files: [],
    selected_file: 0,
    current_hunk: null,
    filter: null,
    reviewed_count: 0,
    total_count: 0,
    review_bucket_er_dir: "/tmp/easy-review-browser-story",
    ai: {
      fresh: true,
      stale_reason: null,
      summary_markdown: null,
      agent_summaries: {},
      high: 0,
      med: 0,
      low: 0,
      local_comment_count: 0,
      github_comment_count: 0,
      comments: 0,
      questions: 0,
      notes: 0,
      threads: [],
      findings: [],
      arbiter_dropped: 0,
      arbiter_merged: 0,
      arbiter_unmatched: 0,
      arbiter_regraded: 0,
      not_posted: 0,
      recurring: 0,
      file_risks: [],
      resolved_findings: [],
      dropped_findings: [],
      min_trust_default: "informational",
      has_review_json: false,
      eligible_comment_count: 0,
      accepted_to_validate: 0,
      triage: null,
      checklist: null,
      diagrams: [],
      diagram_presets: diagramPresetsFixture,
      detached: [],
    },
    pr: null,
    panels: { left: true, tree: true, right: true },
    theme: "dark",
    watch_active: false,
    watch_status: { active: false, branch: null, root_path: null },
    worktrees: [],
    projects: [],
    local_branch: null,
    notification: null,
    tabs: [],
    active_tab: 0,
    browser_annotations: { rows: items, error: null },
    browser: {
      url: SAMPLE_HTML,
      layout: "split",
      split_ratio: 0.45,
      annotate_mode: annotateMode,
      show_tooltips: false,
      nav: NO_NAV,
      annotation_input_isolated: true,
    },
  };
}

export const EmptyState: Story = {
  render: () => ({
    Component: BrowserView,
    onMount: () => {
      setupAnnotations([]);
    },
  }),
};

export const WithAnnotations: Story = {
  render: () => ({
    Component: BrowserView,
    onMount: () => {
      setupAnnotations([
        note("ann-1", 1, "button:nth-of-type(1)", "Primary button copy reads awkwardly — try 'Continue'."),
        note("ann-2", 2, "button:nth-of-type(2)", "Secondary action lacks visual hierarchy."),
        note("ann-3", 4, ".card h3", "Card heading needs better hierarchy.", false),
      ]);
    },
  }),
};

export const AnnotatingHover: Story = {
  render: () => ({
    Component: BrowserView,
    onMount: () => {
      setupAnnotations([], true);
      setTimeout(() => {
        window.dispatchEvent(new MessageEvent("message", {
          data: {
            __er_ready: true,
            href: SAMPLE_HTML,
          },
        }));
        window.dispatchEvent(new MessageEvent("message", {
          data: {
            __er_hover_result: true,
            selector: "button:nth-of-type(1)",
            rect: { left: 24, top: 92, width: 122, height: 36 },
            element_context: "button: Primary action",
            dom_context: {
              selector: "button:nth-of-type(1)",
              summary: "button: Primary action",
              node: {
                tag: "button",
                text: "Primary action",
                role: "button",
                classes: [],
                attrs: {},
              },
              rect: { left: 24, top: 92, width: 122, height: 36 },
              parent_chain: [{ tag: "body", text: "Demo page Annotate any element by clicking it while annotate-mode is on.", classes: [], attrs: {} }],
              nearby_text: "Demo page Annotate any element by clicking it while annotate-mode is on.",
              outer_html: "<button>Primary action</button>",
            },
          },
        }));
      }, 100);
    },
  }),
};

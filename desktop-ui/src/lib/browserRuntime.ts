import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { FrameMessage } from "$lib/protocol/generated/FrameMessage";
import type { FrameShortcut } from "$lib/protocol/generated/FrameShortcut";
import type { FrameTarget } from "$lib/protocol/generated/FrameTarget";
import type { PageMessage } from "$lib/protocol/generated/PageMessage";
import type { TabKey } from "$lib/protocol/generated/TabKey";

export const BROWSER_RUNTIME_EVENT = "er://browser-runtime";

export function acceptsRuntimeMessage(
  message: BrowserRuntimeMessage,
  tab: TabKey | null,
  generation: number,
): boolean {
  return tab !== null && message.tab === tab && message.generation >= generation;
}

const SHORTCUTS: Record<FrameShortcut, string> = {
  browser_cycle: "browser-cycle",
  browser_fullscreen: "browser-fullscreen",
  export_review: "export-review",
  dismiss_overlay: "dismiss-overlay",
};

function parsedDomContext(json: string | null): unknown {
  if (json === null) return null;
  try {
    const value: unknown = JSON.parse(json);
    return value && typeof value === "object" ? value : null;
  } catch {
    return null;
  }
}

function targetFields(target: FrameTarget) {
  return {
    selector: target.selector,
    element_context: target.element_context,
    dom_context: parsedDomContext(target.dom_context_json),
  };
}

function ready(document: number, href: string): Record<string, unknown> {
  return { __er_ready: true, __er_document: String(document), href };
}

function frameRecord(body: FrameMessage, document: number): Record<string, unknown> {
  switch (body.kind) {
    case "ready":
      return ready(document, body.href);
    case "location":
      return { __er_location: true, href: body.href };
    case "annotate_off":
      return { __er_annotate_off: true };
    case "annotate_mode_ack":
      return { __er_annotate_mode_ack: true, active: body.active };
    case "shortcut":
      return { __er_shortcut: SHORTCUTS[body.shortcut] };
    case "hover":
      return { __er_hover_result: true, rect: body.target.rect, ...targetFields(body.target) };
    case "click": {
      const rect = body.target.rect ?? { left: 0, top: 0, width: 24, height: 24 };
      return {
        __er_annotate: true,
        x: rect.left,
        y: rect.top,
        w: rect.width,
        h: rect.height,
        ...targetFields(body.target),
      };
    }
    case "composer_cancel":
      return { __er_composer_cancel: true };
    case "composer_submit":
      return {
        __er_composer_submit: true,
        box: body.box,
        viewport: body.viewport,
        selector: body.selector,
        element_context: body.element_context,
        dom_context: parsedDomContext(body.dom_context_json),
        text: body.text,
      };
    case "pin_delete":
      return { __er_pin_delete: true, id: body.id };
    case "query_rect_result":
      return { __er_query_rect_result: true, id: body.id, rect: body.rect };
    case "reanchor_result":
      return { __er_reanchor_result: true, results: body.results };
  }
}

function pageRecord(body: PageMessage, document: number): Record<string, unknown> | null {
  switch (body.kind) {
    case "hello":
    case "ready":
      return ready(document, body.payload.href);
    case "location":
      return { __er_location: true, href: body.payload.href };
    case "exit_annotate":
      return { __er_annotate_off: true };
    case "legacy_composer_submit":
      return {
        __er_composer_submit: true,
        box: body.payload.box,
        viewport: body.payload.viewport,
        selector: body.payload.selector,
        element_context: body.payload.element_context,
        dom_context: parsedDomContext(body.payload.dom_context),
        text: body.payload.text,
      };
    default:
      return null;
  }
}

export function runtimeRecord(message: BrowserRuntimeMessage): Record<string, unknown> | null {
  const { message: runtime, document } = message;
  return runtime.source === "frame" ? frameRecord(runtime.body, document) : pageRecord(runtime.body, document);
}

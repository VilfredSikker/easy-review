import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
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

function parsedDomContext(json: string | null): unknown {
  if (json === null) return null;
  try {
    const value: unknown = JSON.parse(json);
    return value && typeof value === "object" ? value : null;
  } catch {
    return null;
  }
}

function ready(document: number, href: string): Record<string, unknown> {
  return { __er_ready: true, __er_document: String(document), href };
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
  return pageRecord(message.message.body, message.document);
}

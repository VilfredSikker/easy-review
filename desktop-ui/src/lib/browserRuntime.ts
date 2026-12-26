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
    default:
      return null;
  }
}

export function runtimeRecord(message: BrowserRuntimeMessage): Record<string, unknown> | null {
  return pageRecord(message.message.body, message.document);
}

export function readyDocument(message: BrowserRuntimeMessage): string | null {
  const kind = message.message.body.kind;
  if (kind !== "hello" && kind !== "ready") return null;
  return `${message.tab}.${message.generation}.${message.document}`;
}

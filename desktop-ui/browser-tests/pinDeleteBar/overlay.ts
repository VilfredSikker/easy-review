import type { PageView } from "$lib/pageTypes";
import { uiRows } from "$lib/stores/annotationsAdapter";
import { resources } from "$lib/stores/resourceStore";

const KEY = { kind: "ui_annotations", tab: 1 } as const;
resources.show(KEY);

export function annotationsOverlay(raw: PageView): PageView {
  const held = resources.get(KEY)?.value;
  return held?.kind === "ui_annotations" ? { ...raw, ui_annotations: uiRows(held.rows) } : raw;
}

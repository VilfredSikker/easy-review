import { resources, type ResourceStore } from "./resourceStore";

export type Panel = "left" | "tree" | "right";

interface PanelMirrorDeps {
  store: Pick<ResourceStore, "send">;
}

export async function mirrorPanelToggle(panel: Panel, deps: PanelMirrorDeps = { store: resources }): Promise<void> {
  await deps.store.send({ kind: "toggle_panel", panel });
}

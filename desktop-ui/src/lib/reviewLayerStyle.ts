export const HIDDEN_LAYER_STYLE = "visibility:hidden;content-visibility:hidden";

export function hiddenLayerStyle(hidden: boolean): string | undefined {
  return hidden ? HIDDEN_LAYER_STYLE : undefined;
}

export function tourTreeStyle(inTour: boolean): string {
  return inTour ? "display:none" : "display:contents";
}

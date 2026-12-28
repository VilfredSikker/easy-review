export interface PageFocusDeps {
  browserShown: () => boolean;
  windowFocused: () => Promise<boolean>;
  dismiss: () => void;
}

export async function onShellBlur(deps: PageFocusDeps): Promise<void> {
  if (!deps.browserShown()) return;
  if (await deps.windowFocused().catch(() => false)) deps.dismiss();
}

export function watchPageFocus(target: Pick<Window, "addEventListener" | "removeEventListener">, deps: PageFocusDeps): () => void {
  const blurred = () => void onShellBlur(deps);
  target.addEventListener("blur", blurred);
  return () => target.removeEventListener("blur", blurred);
}

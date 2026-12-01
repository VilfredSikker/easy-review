/**
 * The largest screenshot the workspace saves, in decoded bytes. It mirrors
 * `MAX_SCREENSHOT_BYTES` in `crates/er-service/src/ui_annotations.rs`, which
 * refuses anything larger, so the page catches it before the add is sent.
 */
export const MAX_SCREENSHOT_BYTES = 32_000_000;

/** The decoded size of a base64 `data:` URL, without decoding it. */
export function dataUrlBytes(dataUrl: string): number {
  const payload = dataUrl.slice(dataUrl.indexOf(",") + 1).replace(/\s/g, "");
  const padding = payload.endsWith("==") ? 2 : payload.endsWith("=") ? 1 : 0;
  return Math.floor((payload.length * 3) / 4) - padding;
}

/** Why the composer cannot save this screenshot, or null when it can. */
export function screenshotTooLarge(dataUrl: string | null): string | null {
  if (dataUrl === null || dataUrl.length === 0) return null;
  if (dataUrlBytes(dataUrl) <= MAX_SCREENSHOT_BYTES) return null;
  return "The screenshot is too large to save (over 32 MB). Remove it to save the note without it.";
}

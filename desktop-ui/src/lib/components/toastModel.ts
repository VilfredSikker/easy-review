// ADR 0184
import type { ToastMessage } from "$lib/stores/app.svelte";

export function splitToast(
  kind: ToastMessage["kind"],
  message: string,
): { title: string; detail: string } {
  if (kind === "error" || kind === "warn") return { title: message, detail: "" };
  const [title, ...rest] = message.split(" · ");
  return { title, detail: rest.join(" · ") };
}

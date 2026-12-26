import type { TabKey } from "$lib/protocol/generated/TabKey";

export function openPagePreview(tab: TabKey): void {
  const link = document.createElement("a");
  link.href = `/spike/pr/${tab}/tour`;
  document.body.append(link);
  link.click();
  link.remove();
}

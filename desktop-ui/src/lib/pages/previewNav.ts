import type { TabKey } from "$lib/protocol/generated/TabKey";

export async function openPagePreview(tab: TabKey): Promise<void> {
  const [{ goto }, { resolve }] = await Promise.all([import("$app/navigation"), import("$app/paths")]);
  await goto(resolve("/pr/[tab]/tour", { tab: String(tab) }));
}

import { copyToClipboard } from "$lib/clipboard";
import { handoffNotice } from "$lib/handoff";
import { asErError } from "$lib/protocol/client";
import { handoffPacket } from "$lib/tabCommands";
import { app } from "./app.svelte";

export async function copyAsPrompt(ids: string[]): Promise<void> {
  try {
    const packet = await handoffPacket(ids);
    if (packet.included > 0) await copyToClipboard(packet.text);
    const notice = handoffNotice(packet);
    app.showToast(notice.tone, notice.text);
  } catch (e) {
    const message = asErError(e).message;
    app.pushLog("error", "handoff_packet", message);
    app.showToast("error", `Copy as prompt failed: ${message}`);
  }
}

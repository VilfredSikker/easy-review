import type { HandoffPacket } from "$lib/protocol/generated/HandoffPacket";

export const COPY_AS_PROMPT = "Copy as prompt";

export const COPY_AS_PROMPT_TITLE =
  "Copy this as one task for an agent: its ask, file and lines, and its code at the time";

export interface HandoffNotice {
  tone: "success" | "info";
  text: string;
}

function items(n: number): string {
  return n === 1 ? "1 item" : `${n} items`;
}

export function handoffNotice(packet: HandoffPacket): HandoffNotice {
  if (packet.included === 0) {
    return { tone: "info", text: packet.left_out > 0 ? "Too large to copy as a prompt" : "Nothing to copy as a prompt" };
  }
  const copied = `Prompt copied · ${items(packet.included)}`;
  if (packet.left_out === 0) return { tone: "success", text: copied };
  return { tone: "info", text: `${copied}; ${items(packet.left_out)} left out to keep it short` };
}

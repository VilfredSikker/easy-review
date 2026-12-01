import { writeText as tauriWriteText } from "@tauri-apps/plugin-clipboard-manager";

export async function copyToClipboard(text: string): Promise<void> {
  try {
    await tauriWriteText(text);
  } catch (e) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      throw e;
    }
  }
}

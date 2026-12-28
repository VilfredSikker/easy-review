import { invoke } from "@tauri-apps/api/core";
import type { ExportOptions } from "$lib/protocol/generated/ExportOptions";
import type { HandoffPacket } from "$lib/protocol/generated/HandoffPacket";
import type { LineCommits } from "$lib/protocol/generated/LineCommits";
import type { OpenSource } from "$lib/protocol/generated/OpenSource";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { PageView } from "$lib/pageTypes";

let activeTab: () => TabKey | null = () => null;

export function nameShownTab(active: () => TabKey | null): void {
  activeTab = active;
}

const shown = () => ({ tab: activeTab() });

export type SourceAt = { path: string | null; line: number | null };

export function selectedSource(snap: PageView | null): SourceAt {
  const file = snap?.files[snap.selected_file];
  if (!snap || !file) return { path: null, line: null };
  return { path: file.path, line: file.hunks[snap.current_hunk ?? 0]?.new_start ?? null };
}

export function openSource(command: "open_source" | "open_in_vscode", at: SourceAt): Promise<OpenSource> {
  return invoke<OpenSource>(command, { ...shown(), path: at.path, line: at.line });
}

export function revealErFolder(): Promise<void> {
  return invoke<void>("reveal_er_folder", shown());
}

export function lineCommits(path: string, cacheKey: string): Promise<LineCommits> {
  return invoke<LineCommits>("line_commits", { ...shown(), path, cacheKey });
}

export function exportReview(opts: ExportOptions): Promise<string> {
  return invoke<string>("export_review", { ...shown(), opts });
}

export function exportReviewToFile(opts: ExportOptions, path = ""): Promise<string> {
  return invoke<string>("export_review_to_file", { ...shown(), opts, path });
}

export function exportToAgent(): Promise<string> {
  return invoke<string>("export_to_agent", shown());
}

export function handoffPacket(ids: string[]): Promise<HandoffPacket> {
  return invoke<HandoffPacket>("handoff_packet", { ...shown(), ids });
}

import type { FileSnapshot, PillarSnapshot } from "./types";

export const OTHER_FILES_TITLE = "Other files";

export interface PillarFileGroup {
  pillarId: string | null;
  title: string;
  files: FileSnapshot[];
}

export function filesByPillar(
  pillars: readonly PillarSnapshot[],
  files: readonly FileSnapshot[],
): PillarFileGroup[] {
  const byPath = new Map(files.map((f) => [f.path, f]));
  const claimed = new Set<string>();
  const groups: PillarFileGroup[] = [];

  for (const p of pillars) {
    const members: FileSnapshot[] = [];
    const claim = (path: string) => {
      const f = byPath.get(path);
      if (f && !claimed.has(f.path)) {
        claimed.add(f.path);
        members.push(f);
      }
    };
    for (const ref of p.files) {
      claim(ref.path);
      for (const rel of ref.related ?? []) claim(rel.path);
    }
    groups.push({ pillarId: p.id, title: p.title, files: members });
  }

  const rest = files.filter((f) => !claimed.has(f.path));
  if (rest.length > 0) {
    groups.push({ pillarId: null, title: OTHER_FILES_TITLE, files: rest });
  }
  return groups;
}

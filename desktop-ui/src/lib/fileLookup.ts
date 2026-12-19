import type { FileView } from "$lib/pageTypes";

const byList = new WeakMap<readonly FileView[], ReadonlyMap<string, FileView>>();

export function filesByPath(files: readonly FileView[]): ReadonlyMap<string, FileView> {
  let map = byList.get(files);
  if (!map) {
    map = new Map(files.map((f) => [f.path, f]));
    byList.set(files, map);
  }
  return map;
}

export function fileAtPath(files: readonly FileView[] | null | undefined, path: string): FileView | null {
  if (!files) return null;
  return filesByPath(files).get(path) ?? null;
}

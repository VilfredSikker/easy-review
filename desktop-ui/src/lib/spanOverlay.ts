import type { FileView } from "./pageTypes";

interface Entry {
  base: FileView["hunks"];
  hunks: FileView["hunks"];
  source: FileView;
  shown: FileView;
}

export class SpanOverlay {
  private readonly entries = new Map<string, Entry>();

  get size(): number {
    return this.entries.size;
  }

  displayed(file: FileView): FileView {
    const o = this.entries.get(file.path);
    if (!o) return file;
    if (o.source === file) return o.shown;
    if (o.base !== file.hunks) {
      this.entries.delete(file.path);
      return file;
    }
    const shown = { ...file, hunks: o.hunks };
    this.entries.set(file.path, { ...o, source: file, shown });
    return shown;
  }

  set(source: FileView, hunks: FileView["hunks"]): void {
    this.entries.set(source.path, {
      base: source.hunks,
      hunks,
      source,
      shown: { ...source, hunks },
    });
  }

  clear(): void {
    this.entries.clear();
  }

  prune(livePaths: ReadonlySet<string>): void {
    for (const path of this.entries.keys()) {
      if (!livePaths.has(path)) this.entries.delete(path);
    }
  }
}

export class LiveReads {
  private mark: string | null = null;
  private readonly failing = new Set<string>();

  moved(mark: string): boolean {
    if (mark === this.mark) return false;
    this.mark = mark;
    return true;
  }

  succeeded(runId: string): void {
    this.failing.delete(runId);
  }

  failedFirst(runId: string): boolean {
    this.mark = null;
    if (this.failing.has(runId)) return false;
    this.failing.add(runId);
    return true;
  }
}

export function latestOnly<T>(): (read: () => Promise<T>, apply: (value: T) => void) => void {
  let asked = 0;
  let applied = 0;
  return (read, apply) => {
    const ask = ++asked;
    void read().then(
      (value) => {
        if (ask < applied) return;
        applied = ask;
        apply(value);
      },
      () => {},
    );
  };
}

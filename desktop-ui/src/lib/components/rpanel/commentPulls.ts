export type CommentPullStatus = "pulling" | "synced" | "failed";

const MAX_KEYS = 128;

export class CommentPulls {
  private shownKey: string | null = null;

  constructor(private readonly statuses: Map<string, CommentPullStatus>) {}

  status(key: string | null): CommentPullStatus | null {
    return key === null ? null : (this.statuses.get(key) ?? null);
  }

  show(key: string | null) {
    if (key === this.shownKey) return;
    this.shownKey = key;
    if (key !== null && this.statuses.get(key) === "failed") this.statuses.delete(key);
  }

  autoPullDue(key: string): boolean {
    this.show(key);
    return this.statuses.get(key) === undefined;
  }

  async run(key: string | null, pull: () => Promise<void>, currentKey: () => string | null): Promise<void> {
    if (key === null) {
      await pull().catch(() => {});
      return;
    }
    this.statuses.set(key, "pulling");
    let outcome: CommentPullStatus = "synced";
    try {
      await pull();
    } catch {
      outcome = "failed";
    }
    if (currentKey() !== key) this.statuses.delete(key);
    else this.record(key, outcome);
  }

  private record(key: string, status: CommentPullStatus) {
    this.statuses.delete(key);
    this.statuses.set(key, status);
    if (this.statuses.size > MAX_KEYS) {
      const oldest = this.statuses.keys().next().value;
      if (oldest !== undefined) this.statuses.delete(oldest);
    }
  }
}

// ADR 0121
export const PENDING_REVIEW_TTL_MS = 90_000;
export const PENDING_REVIEW_LIMIT = 6;

export class RecentPendingReviews<T> {
  private readonly held = new Map<string, { review: T; at: number }>();

  constructor(
    private readonly ttlMs = PENDING_REVIEW_TTL_MS,
    private readonly limit = PENDING_REVIEW_LIMIT,
    private readonly now: () => number = () => Date.now(),
  ) {}

  get(key: string): T | undefined {
    const entry = this.held.get(key);
    if (!entry) return undefined;
    this.held.delete(key);
    if (this.now() - entry.at > this.ttlMs) return undefined;
    this.held.set(key, entry);
    return entry.review;
  }

  forget(key: string): void {
    this.held.delete(key);
  }

  put(key: string, review: T): void {
    this.held.delete(key);
    this.held.set(key, { review, at: this.now() });
    while (this.held.size > this.limit) {
      const oldest = this.held.keys().next().value;
      if (oldest === undefined) break;
      this.held.delete(oldest);
    }
  }
}

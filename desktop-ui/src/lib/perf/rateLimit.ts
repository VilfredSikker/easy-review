export class RateLimiter {
  private readonly buckets = new Map<string, { t: number; n: number }>();

  constructor(private readonly clock: () => number = Date.now) {}

  allow(key: string, maxPerSec: number): boolean {
    const now = this.clock();
    let entry = this.buckets.get(key);
    if (!entry || now - entry.t >= 1000) {
      entry = { t: now, n: 0 };
      this.buckets.set(key, entry);
    }
    if (entry.n >= maxPerSec) return false;
    entry.n += 1;
    return true;
  }
}

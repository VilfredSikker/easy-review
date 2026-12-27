export const THUMBNAIL_CACHE_LIMIT = 32;

export class ThumbnailCache {
  readonly #entries = new Map<string, string>();

  constructor(readonly limit: number = THUMBNAIL_CACHE_LIMIT) {}

  get size(): number {
    return this.#entries.size;
  }

  get(assetId: string): string | undefined {
    const dataUrl = this.#entries.get(assetId);
    if (dataUrl === undefined) return undefined;
    this.#entries.delete(assetId);
    this.#entries.set(assetId, dataUrl);
    return dataUrl;
  }

  set(assetId: string, dataUrl: string): void {
    this.#entries.delete(assetId);
    this.#entries.set(assetId, dataUrl);
    while (this.#entries.size > this.limit) {
      const oldest = this.#entries.keys().next().value;
      if (oldest === undefined) break;
      this.#entries.delete(oldest);
    }
  }
}

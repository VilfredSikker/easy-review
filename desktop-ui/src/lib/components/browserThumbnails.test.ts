import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { THUMBNAIL_CACHE_LIMIT, ThumbnailCache } from "./browserThumbnails";

const card = readFileSync(
  join(dirname(fileURLToPath(import.meta.url)), "BrowserAnnotationsCard.svelte"),
  "utf8",
);

describe("ThumbnailCache", () => {
  it("keeps at most its limit of screenshots", () => {
    const cache = new ThumbnailCache(2);
    cache.set("a", "data:a");
    cache.set("b", "data:b");
    cache.set("c", "data:c");
    expect(cache.size).toBe(2);
    expect(cache.get("a")).toBeUndefined();
    expect(cache.get("c")).toBe("data:c");
  });

  it("evicts the least recently read screenshot first", () => {
    const cache = new ThumbnailCache(2);
    cache.set("a", "data:a");
    cache.set("b", "data:b");
    expect(cache.get("a")).toBe("data:a");
    cache.set("c", "data:c");
    expect(cache.get("b")).toBeUndefined();
    expect(cache.get("a")).toBe("data:a");
  });

  it("defaults to a bounded size", () => {
    const cache = new ThumbnailCache();
    for (let i = 0; i <= THUMBNAIL_CACHE_LIMIT; i++) cache.set(`asset-${i}`, `data:${i}`);
    expect(cache.size).toBe(THUMBNAIL_CACHE_LIMIT);
  });
});

describe("BrowserAnnotationsCard thumbnails", () => {
  it("reads through the bounded cache", () => {
    expect(card).toContain("new ThumbnailCache()");
    expect(card).not.toContain("new Map<string, string>()");
  });

  it("forgets a request once it settles, so an empty or evicted asset is read again", () => {
    expect(card).toContain(".finally(() => {\n        requestedAssets.delete(assetId);");
  });
});

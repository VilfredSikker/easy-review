import { resourceClient } from "$lib/protocol/client";
import type { ErError } from "$lib/protocol/generated/ErError";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { ReviewRevision } from "$lib/protocol/generated/ReviewRevision";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import { annotationsResource } from "./annotationsResource.svelte";

const client = resourceClient();

/** One key read on fetch; a refusal rejects with its text, as the old commands do. */
async function fetchOne(key: ResourceKey): Promise<Resource> {
  try {
    const [entry] = await client.fetch([key]);
    return entry.value;
  } catch (e) {
    throw (e as ErError).message;
  }
}

export async function readReviewJson(): Promise<string> {
  const tab = annotationsResource.fetchedTab();
  if (tab === null) throw new Error("No review.json found");
  const value = await fetchOne({ kind: "review_json", tab });
  if (value.kind === "review_json" && value.json !== null) return value.json;
  throw new Error("No review.json found");
}

export async function listReviewRevisions(): Promise<ReviewRevision[]> {
  const tab = annotationsResource.fetchedTab();
  if (tab === null) return [];
  const value = await fetchOne({ kind: "review_revisions", tab });
  return value.kind === "review_revisions" ? value.revisions : [];
}

export async function readBrowserAsset(assetId: string): Promise<string> {
  const tab = annotationsResource.fetchedTab();
  if (tab === null) throw new Error("No tab to read the screenshot from");
  const value = await fetchOne({ kind: "browser_asset", tab, asset_id: assetId });
  return value.kind === "browser_asset" ? value.dataUrl : "";
}

export async function readDraftImage(tab: TabKey, assetId: string): Promise<string> {
  const value = await fetchOne({ kind: "browser_asset", tab, asset_id: assetId });
  return value.kind === "browser_asset" ? value.dataUrl : "";
}

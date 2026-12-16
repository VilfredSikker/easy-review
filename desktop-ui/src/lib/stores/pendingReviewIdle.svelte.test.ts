import { plugin } from "bun";
import { describe, expect, it, mock } from "bun:test";
import { compileModule } from "svelte/compiler";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";

// ADR 0123
plugin({
  name: "pending-review-runes",
  setup(build) {
    build.onLoad(
      { filter: /stores\/(pendingReview|pendingReviewFixture|prStatusShown)\.svelte\.ts$/ },
      async ({ path }) => {
        const ts = await Bun.file(path).text();
        const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
        return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
      },
    );
  },
});

void mock.module("svelte/reactivity", () => import("../../../node_modules/svelte/src/reactivity/index-client.js"));
void mock.module("./pageView.svelte", () => ({ pageView: { current: null, overlay: () => {}, readTabs: () => {} } }));
void mock.module("./app.svelte", () => ({ app: { routeCmds: () => {}, showToast: () => {}, cmd: () => Promise.resolve() } }));

let reviewReads = 0;
void mock.module("./githubResource.svelte", () => ({
  getPendingReview: () => {
    reviewReads += 1;
    return Promise.resolve({ pr_number: 7, review_id: null, comments: [], viewer: null, review_request: null });
  },
  addPendingReviewComment: () => Promise.reject(new Error("unused")),
  removePendingReviewComment: () => Promise.reject(new Error("unused")),
}));

const { openIdlePrTab } = await import("./pendingReviewFixture.svelte");

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("an idle PR tab", () => {
  it("reads its PR status and its pending review once", async () => {
    let statusReads = 0;
    const close = openIdlePrTab({
      fetch: async (keys: ResourceKey[]) => {
        statusReads += 1;
        await tick();
        return keys.map((key) => ({
          key,
          version: 1,
          value: {
            kind: "pr_status",
            status: { owner: "o", repo: "r", number: 7 },
            fetching: false,
          },
        })) as never;
      },
      versions: () => Promise.resolve([]),
      send: () => Promise.resolve({ changed: [], created: null }),
      onChanged: () => Promise.resolve(() => {}),
    });
    for (let i = 0; i < 100; i += 1) await tick();
    close();

    expect(reviewReads).toBe(1);
    expect(statusReads).toBe(1);
  });
});

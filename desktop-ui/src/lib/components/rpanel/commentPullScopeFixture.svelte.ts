import { SvelteMap } from "svelte/reactivity";
import { CommentPulls, type CommentPullStatus } from "./commentPulls";
import { autoPullWhileMounted, followShownPr } from "./commentPullScope.svelte";

export function openPanels(initial: string) {
  const pulls = new CommentPulls(new SvelteMap<string, CommentPullStatus>());
  let shown = $state(initial);
  let made = 0;
  const offline = () => {
    made += 1;
    return Promise.reject(new Error("offline"));
  };
  let leaveTab = () => {};
  let unmount = () => {};
  return {
    enterTab() {
      leaveTab = $effect.root(() => followShownPr(pulls, () => shown));
    },
    leaveTab: () => leaveTab(),
    mount() {
      unmount = $effect.root(() => {
        autoPullWhileMounted(pulls, () => shown, () => void pulls.run(shown, offline, () => shown));
      });
    },
    unmount: () => unmount(),
    show(key: string) {
      shown = key;
    },
    pulls: () => made,
  };
}

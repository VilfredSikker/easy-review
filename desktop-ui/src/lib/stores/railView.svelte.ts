// ADR 0072
import { pageView } from "./pageView.svelte";
import { tabsResource } from "./tabsResource.svelte";
import { sessionResource } from "./sessionResource.svelte";
import { localScopes, viewIsPr, type LocalScope } from "$lib/scopeRail";
import type { TabSummary } from "$lib/pageTypes";

const lastSourceWasPr = $state<Record<string, boolean>>({});

function tabKey(tab: TabSummary | null): string {
  if (!tab) return "";
  return `${tab.idx}:${tab.repo_root}:${tab.branch ?? ""}:${tab.pr_number ?? ""}`;
}

export function railView() {
  const snapshot = $derived(pageView.current);
  const mode = $derived(snapshot?.mode ?? "branch");
  const activeTab = $derived(tabsResource.activeTab);
  const key = $derived(tabKey(activeTab));
  const remote = $derived(activeTab?.kind === "remote_pr");
  const readOnly = $derived(
    remote || (activeTab?.kind === "local_branch" && !snapshot?.local_branch_checked_out),
  );
  const tourScope = $derived(snapshot?.tour?.scope);
  const isPr = $derived(viewIsPr(mode, tourScope, remote, lastSourceWasPr[key] ?? false));
  const scopes = $derived<LocalScope[]>(
    localScopes({ remote, readOnly, features: sessionResource.features }),
  );

  $effect(() => {
    if (!snapshot || mode === "history") return;
    const wasPr = viewIsPr(mode, tourScope, remote, false);
    if (lastSourceWasPr[key] !== wasPr) lastSourceWasPr[key] = wasPr;
  });

  return {
    get mode() {
      return mode;
    },
    get remote() {
      return remote;
    },
    get isPr() {
      return isPr;
    },
    get scopes() {
      return scopes;
    },
  };
}

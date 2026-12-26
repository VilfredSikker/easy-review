<script lang="ts">
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import { KnowledgeData } from "$lib/components/repoHome/knowledge/knowledgeData";
  import { parseDocFilter, type DocFilter } from "$lib/components/repoHome/knowledge/knowledgeModel";
  import KnowledgePage from "$lib/components/repoHome/knowledge/KnowledgePage.svelte";

  const nav = getNavigator();
  const home = getRepoHome();
  const data = new KnowledgeData(getBackend(), () => {
    const remote = home.project?.remote?.trim();
    return remote ? { remote, root: home.root } : null;
  });

  const route = $derived.by(() => {
    const current = nav.current;
    return current?.to === "repo" ? current : null;
  });
  const filter = $derived(parseDocFilter(route?.filter));

  function routeTo(doc: string | undefined, shown: DocFilter) {
    return {
      to: "repo" as const,
      project: page.params.project ?? "",
      page: "knowledge" as const,
      ...(doc ? { doc } : {}),
      ...(shown === "all" ? {} : { filter: shown }),
    };
  }
</script>

<KnowledgePage
  knowledge={data.knowledge}
  canStamp={data.root !== ""}
  {filter}
  docId={route?.doc}
  docHref={(id) => nav.href(routeTo(id, filter))}
  onfilter={(shown) => void nav.go(routeTo(route?.doc, shown), { replace: true })}
  onedit={(edit) => data.edit(edit)}
  onrefresh={(ids) => data.refresh(ids)}
/>

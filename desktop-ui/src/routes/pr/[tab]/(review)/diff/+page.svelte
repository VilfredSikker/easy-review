<script lang="ts">
  import type { Attachment } from "svelte/attachments";
  import type { TabKey } from "$lib/protocol/generated/TabKey";
  import { getNavigator } from "$lib/nav/navigator";
  import { getTabData } from "$lib/pages/tabData";
  import { getDiffLists } from "$lib/diffList/diffLists.svelte";

  const nav = getNavigator();
  const tab = getTabData();
  const lists = getDiffLists();

  const file = $derived.by(() => {
    const route = nav.current;
    return route?.to === "diff" ? (route.file ?? null) : null;
  });

  function toFile(path: string | null, key: TabKey | null): Attachment {
    return () => {
      if (path !== null && key !== null) lists.list("diff").nav.aimAtFile(key, path);
    };
  }
</script>

<div class="hidden" {@attach toFile(file, tab.key)}></div>

<script lang="ts">
  import { page } from "$app/state";
  import { getNavigator } from "$lib/nav/navigator";
  import RouteError from "$lib/components/shell/RouteError.svelte";

  const nav = getNavigator();
</script>

<RouteError status={page.status} message={page.error?.message ?? ""} links={[{ href: nav.href({ to: "inbox" }), text: "Go to the inbox" }]} />

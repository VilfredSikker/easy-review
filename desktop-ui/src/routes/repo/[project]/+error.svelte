<script lang="ts">
  import { page } from "$app/state";
  import { getNavigator } from "$lib/nav/navigator";
  import RouteError from "$lib/components/shell/RouteError.svelte";

  const nav = getNavigator();
  const project = $derived(page.params.project ?? "");
  const links = $derived([
    { href: nav.href({ to: "repo", project, page: "architecture" }), text: "Back to the map" },
    { href: nav.href({ to: "repo", project, page: "overview" }), text: "Repo Home" },
  ]);
</script>

<RouteError status={page.status} message={page.error?.message ?? ""} {links} />

<script lang="ts">
  import "@fontsource/dm-sans/400.css";
  import "@fontsource/dm-sans/500.css";
  import "@fontsource/dm-sans/600.css";
  import "@fontsource/dm-sans/700.css";
  import "@fontsource/jetbrains-mono/400.css";
  import "@fontsource/jetbrains-mono/500.css";
  import "../app.css";
  import { onDestroy, type Snippet } from "svelte";
  import { page } from "$app/state";
  import { resolve } from "$app/paths";
  import { afterNavigate, goto, preloadCode } from "$app/navigation";
  import App from "../App.svelte";
  import { isSpikeRoute } from "$lib/pages/prTab";
  import { resources } from "$lib/stores/resourceStore";
  import { app } from "$lib/stores/app.svelte";
  import { createNavigator, setNavigator, type NavigatorDeps } from "$lib/nav/navigator";
  import { RouteFollower } from "$lib/nav/routeFollower";
  import { routeIdOf } from "$lib/nav/routes";
  import { createBackend, setBackend } from "$lib/backend/backend";

  const { children }: { children: Snippet } = $props();

  const pageRoutes = new Set(
    Object.keys(import.meta.glob("./**/+page.svelte")).map((file) => file.slice(1, -"/+page.svelte".length) || "/"),
  );

  const backend = createBackend({ resources });
  backend.start();
  setBackend(backend);
  onDestroy(() => backend.stop());

  const nav = setNavigator(
    createNavigator({
      goto: goto as NavigatorDeps["goto"],
      page,
      preloadCode: preloadCode as NavigatorDeps["preloadCode"],
      afterNavigate,
      resolve: resolve as NavigatorDeps["resolve"],
    }),
  );
  new RouteFollower({
    nav,
    resources: { load: (key) => backend.resources.load(key) },
    send: (command) => backend.resources.send(command),
    toasts: { error: (text) => app.showToast("error", text) },
    served: (route) => pageRoutes.has(routeIdOf(route)),
  });
</script>

{#if isSpikeRoute(page.route.id)}
  {@render children()}
{:else}
  <App />
{/if}

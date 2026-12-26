<script lang="ts">
  import "@fontsource/dm-sans/400.css";
  import "@fontsource/dm-sans/500.css";
  import "@fontsource/dm-sans/600.css";
  import "@fontsource/dm-sans/700.css";
  import "@fontsource/jetbrains-mono/400.css";
  import "@fontsource/jetbrains-mono/500.css";
  import "../app.css";
  import { onMount, type Snippet } from "svelte";
  import { page } from "$app/state";
  import App from "../App.svelte";
  import { isSpikeRoute } from "$lib/pages/prTab";
  import { resources } from "$lib/stores/resourceStore";

  const { children }: { children: Snippet } = $props();

  onMount(() => {
    void resources.start();
    return () => resources.stop();
  });
</script>

{#if isSpikeRoute(page.route.id)}
  {@render children()}
{:else}
  <App />
{/if}

<script lang="ts">
  import "@fontsource/dm-sans/400.css";
  import "@fontsource/dm-sans/500.css";
  import "@fontsource/dm-sans/600.css";
  import "@fontsource/dm-sans/700.css";
  import "@fontsource/jetbrains-mono/400.css";
  import "@fontsource/jetbrains-mono/500.css";
  import "../app.css";
  import type { Snippet } from "svelte";
  import { page } from "$app/state";
  import App from "../App.svelte";
  import { prPageOf } from "$lib/pages/prTab";

  const { children }: { children: Snippet } = $props();
</script>

{#if prPageOf(page.route.id) !== null}
  {@render children()}
{:else}
  <App />
{/if}

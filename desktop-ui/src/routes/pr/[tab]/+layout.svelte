<script lang="ts">
  import type { Snippet } from "svelte";
  import ReviewArea from "$lib/components/shell/ReviewArea.svelte";

  const { children }: { children: Snippet } = $props();
</script>

<ReviewArea />
{@render children()}

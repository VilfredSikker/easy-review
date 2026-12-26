<script lang="ts">
  import EmptyState from "$lib/components/EmptyState.svelte";
  import { welcomeFillsNow } from "$lib/welcomeFills";

  const fills = $derived(welcomeFillsNow());
</script>

<EmptyState inShell={!fills} />

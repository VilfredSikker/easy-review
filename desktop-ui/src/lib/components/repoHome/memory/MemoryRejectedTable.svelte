<script lang="ts">
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
  import { scopeLabel } from "./memoryPageModel";

  const { rows }: { rows: MemoryRow[] } = $props();

  const columns: Column<MemoryRow>[] = [
    { label: "Entry", value: (row) => row.text },
    { label: "Scope", value: scopeLabel },
    { label: "Rejected on", value: (row) => row.updatedAt.slice(0, 10) },
  ];
</script>

<div class="overflow-x-auto" data-testid="memory-rejected">
  <DataTable {columns} {rows} rowKey={(row) => row.id} empty="Nothing rejected" />
</div>

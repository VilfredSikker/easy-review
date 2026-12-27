<script module lang="ts">
  import type { Snippet } from "svelte";

  export interface Column<Row> {
    label: string;
    value: (row: Row) => string | number;
    numeric?: boolean;
    cell?: Snippet<[Row]>;
  }

  const TH = "px-2 py-1.5 text-left text-[10px] font-semibold uppercase tracking-[.05em] text-fg-3";
  const TH_NUM = `${TH} text-right`;
  const TD = "border-t border-hairline px-2 py-1.5 text-[12px] text-fg-2";
  const TD_NUM = `${TD} text-right font-mono`;
  const EMPTY = "border-t border-hairline px-2 py-1.5 text-[12px] text-fg-3";
</script>

<script lang="ts" generics="Row">
  interface Props {
    columns: Column<Row>[];
    rows: Row[];
    rowKey: (row: Row) => string;
    empty?: string;
  }

  const { columns, rows, rowKey, empty }: Props = $props();
</script>

<table class="w-full border-collapse">
  <thead>
    <tr>
      {#each columns as column (column.label)}
        <th class={column.numeric ? TH_NUM : TH} scope="col">{column.label}</th>
      {/each}
    </tr>
  </thead>
  <tbody>
    {#each rows as row (rowKey(row))}
      <tr>
        {#each columns as column (column.label)}
          <td class={column.numeric ? TD_NUM : TD}>
            {#if column.cell}{@render column.cell(row)}{:else}{column.value(row)}{/if}
          </td>
        {/each}
      </tr>
    {:else}
      {#if empty}
        <tr><td class={EMPTY} colspan={columns.length}>{empty}</td></tr>
      {/if}
    {/each}
  </tbody>
</table>

<script module lang="ts">
  export interface FilterChip<Value extends string> {
    value: Value;
    label: string;
    count?: number;
  }
</script>

<script lang="ts" generics="Value extends string">
  import Segmented from "$lib/components/settings/Segmented.svelte";

  interface Props {
    options: FilterChip<Value>[];
    value: Value;
    ariaLabel: string;
    onchange: (value: Value) => void;
  }

  const { options, value, ariaLabel, onchange }: Props = $props();

  const byValue = $derived(new Map<string, FilterChip<Value>>(options.map((o) => [o.value, o])));

  function chipText(key: string): string {
    const option = byValue.get(key);
    if (!option) return key;
    return option.count === undefined ? option.label : `${option.label} ${option.count}`;
  }

  function pick(key: string) {
    const option = byValue.get(key);
    if (option) onchange(option.value);
  }
</script>

<Segmented options={options.map((o) => o.value)} {value} {ariaLabel} display={chipText} onchange={pick} />

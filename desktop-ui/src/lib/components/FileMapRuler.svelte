<script lang="ts">
  import RulerBase from "./RulerBase.svelte";
  import { fileMapGroups, type RulerFilter } from "$lib/rulerGeometry";
  import type { FileView } from "$lib/pageTypes";

  interface Props {
    files: readonly FileView[];
    currentPath: string | null;
    onGoto: (path: string) => void;
    filter?: RulerFilter;
  }
  const { files, currentPath, onGoto, filter }: Props = $props();

  const groups = $derived(fileMapGroups(files, currentPath, filter));
</script>

<RulerBase {groups} {onGoto} label="File map" heading="Files changed" />

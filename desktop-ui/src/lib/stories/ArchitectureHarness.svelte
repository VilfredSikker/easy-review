<script lang="ts">
  import { untrack } from "svelte";
  import ArchitecturePage from "$lib/components/repoHome/architecture/ArchitecturePage.svelte";
  import { EMPTY_STATE, patched, type ArchState, type Patch } from "$lib/components/repoHome/architecture/archState";
  import { ArchView, type ArchBackend } from "$lib/components/repoHome/architecture/archView.svelte";
  import { LEDGER_ROOT } from "$lib/components/repoHome/architecture/archFixture";

  interface Props {
    backend: ArchBackend;
    start?: Partial<ArchState>;
  }
  const { backend, start = {} }: Props = $props();

  let shown = $state<ArchState>(untrack(() => ({ ...EMPTY_STATE, ...start })));
  const view = new ArchView(
    untrack(() => backend),
    () => ({ remote: "northwind/ledger", root: LEDGER_ROOT }),
    () => ({ lens: shown.lens, pr: shown.pr }),
  );

  function change(patch: Patch) {
    shown = patched(shown, patch);
  }
</script>

<div class="flex h-screen flex-col bg-bg">
  <ArchitecturePage {view} state={shown} onchange={change} project={{ name: "ledger", remote: "northwind/ledger" }} />
</div>

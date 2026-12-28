<script lang="ts">
  import { BUTTON, BUTTON_PRIMARY } from "./archStyle";

  interface Props {
    repo: string;
    runtimeMissing: boolean;
    extracting: boolean;
    onextract: () => void;
    onimport: (json: string) => void;
  }
  const { repo, runtimeMissing, extracting, onextract, onimport }: Props = $props();

  let picker: HTMLInputElement | undefined = $state();

  async function picked(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (file) onimport(await file.text());
  }
</script>

<div class="mx-auto flex max-w-[380px] flex-col items-center gap-2.5 p-5 pt-16 text-center" data-testid={runtimeMissing ? "arch-no-runtime" : "arch-no-map"}>
  <input bind:this={picker} class="hidden" type="file" accept=".json,application/json" onchange={picked} data-testid="arch-empty-import-file" />
  {#if runtimeMissing}
    <h3 class="m-0 text-[14px] font-semibold text-fg">er Map needs Node 18 or later, or Bun</h3>
    <p class="m-0 text-[12.5px] text-fg-3">Neither is on your PATH. Install one and extract again, or import an architecture.json you made elsewhere.</p>
    <div class="flex flex-wrap justify-center gap-1.5">
      <button type="button" class={BUTTON} onclick={() => picker?.click()}>Import architecture.json</button>
      <button type="button" class={BUTTON} disabled={extracting} onclick={onextract}>{extracting ? "Checking…" : "Check again"}</button>
    </div>
  {:else}
    <h3 class="m-0 text-[14px] font-semibold text-fg">No map of {repo} yet</h3>
    <p class="m-0 text-[12.5px] text-fg-3">
      er Map reads the default branch at its head commit and draws the parts and how they call each other. It runs on this machine with no agent and takes up to a minute.
    </p>
    <div class="flex flex-wrap justify-center gap-1.5">
      <button type="button" class={BUTTON_PRIMARY} disabled={extracting} onclick={onextract}>{extracting ? "Extracting the map…" : "Extract the map"}</button>
      <button type="button" class={BUTTON} onclick={() => picker?.click()}>Import architecture.json</button>
    </div>
  {/if}
</div>

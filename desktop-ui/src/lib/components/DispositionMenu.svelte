<script lang="ts">
  import AnchoredMenu from "$lib/components/ui/AnchoredMenu.svelte";
  import { anchoredMenuPosition } from "$lib/anchoredMenu";
  import { DISPOSITION_CHOICES, MAX_DISPOSITION_REASON_CHARS } from "$lib/dispositions";
  import type { Disposition } from "$lib/protocol/generated/Disposition";

  interface Props {
    resolved: boolean;
    label?: string;
    onanswer: (disposition: Disposition, reason: string, remember: boolean) => void;
  }

  const { resolved, label, onanswer }: Props = $props();

  let open = $state(false);
  let pos = $state({ top: 0, left: 0 });
  let reason = $state("");
  let remember = $state(false);

  function toggle(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    pos = anchoredMenuPosition(r, window.innerWidth);
    open = !open;
  }

  function close() {
    open = false;
    reason = "";
    remember = false;
  }

  function answer(disposition: Disposition) {
    const given = reason;
    const kept = remember;
    close();
    onanswer(disposition, given, kept);
  }
</script>

<button
  type="button"
  onclick={toggle}
  aria-haspopup="menu"
  aria-label={label}
  aria-expanded={open}
  title="Answer this finding: fixed, wrong, intentional or doesn't matter"
  class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover hover:text-del-fg {open ? 'bg-hover' : ''}"
>Dismiss finding</button>

{#if open}
  <AnchoredMenu {pos} onClose={close}>
    <input
      bind:value={reason}
      maxlength={MAX_DISPOSITION_REASON_CHARS}
      onkeydown={(e) => {
        if (e.key === "Escape") close();
      }}
      placeholder="Why? (optional)"
      aria-label="Reason (optional)"
      class="mx-3 my-1.5 w-[calc(100%-1.5rem)] bg-transparent border-b border-hairline text-[12px] text-fg-2 outline-none placeholder:text-muted"
    />
    <label
      class="mx-3 mb-1 flex items-center gap-1.5 text-[11.5px] {reason.trim() === '' ? 'text-muted' : 'text-fg-3'}"
      title="Keep the reason in this repository's memory, so later reviews stop raising it"
    >
      <input type="checkbox" bind:checked={remember} disabled={reason.trim() === ""} />
      Remember why for this repository
    </label>
    {#each DISPOSITION_CHOICES as choice (choice.kind)}
      <button
        type="button"
        role="menuitem"
        title={choice.title}
        disabled={choice.kind === "fixed" && resolved}
        onclick={() => answer(choice.kind)}
        class="w-full text-left px-3 py-1.5 text-[12px] hover:bg-hover disabled:opacity-40 {choice.kind === 'fixed' ? 'text-fg-2' : 'text-del-fg'}"
      >{choice.label}</button>
    {/each}
  </AnchoredMenu>
{/if}

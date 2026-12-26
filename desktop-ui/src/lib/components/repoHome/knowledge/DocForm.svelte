<script lang="ts">
  import { untrack } from "svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { parseRoutes } from "./knowledgeModel";

  export interface DocDraft {
    title: string;
    body: string;
    routes: string[];
  }

  interface Props {
    heading: string;
    initial?: DocDraft;
    busy: boolean;
    onsave: (draft: DocDraft) => void;
    oncancel: () => void;
  }
  const { heading, initial, busy, onsave, oncancel }: Props = $props();

  let title = $state(untrack(() => initial?.title ?? ""));
  let routes = $state(untrack(() => initial?.routes.join("\n") ?? ""));
  let body = $state(untrack(() => initial?.body ?? ""));

  const field = "w-full rounded-md border border-border bg-bg px-2.5 py-1.5 text-[13px] text-fg";
</script>

<form
  class="flex flex-col gap-2.5"
  aria-label={heading}
  onsubmit={(e) => {
    e.preventDefault();
    onsave({ title: title.trim(), body, routes: parseRoutes(routes) });
  }}
>
  <h2 class="m-0 text-[15px] font-semibold text-fg">{heading}</h2>
  <label class="flex flex-col gap-1 text-[12px] text-fg-3">Title<input class={field} bind:value={title} /></label>
  <label class="flex flex-col gap-1 text-[12px] text-fg-3"
    >Routes, one path pattern per line<textarea class="{field} font-mono" rows="3" bind:value={routes}></textarea></label
  >
  <label class="flex flex-col gap-1 text-[12px] text-fg-3"
    >Text<textarea class="{field} font-mono" rows="12" bind:value={body}></textarea></label
  >
  <div class="flex gap-1.5">
    <Button type="submit" variant="primary" disabled={busy || title.trim() === ""}>Save</Button>
    <Button onclick={oncancel}>Cancel</Button>
  </div>
</form>

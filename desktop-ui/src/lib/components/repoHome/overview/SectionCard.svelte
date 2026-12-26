<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    name: string;
    note?: string;
    link?: { href: string; label: string };
    wide?: boolean;
    children: Snippet;
  }
  const { title, name, note, link, wide = false, children }: Props = $props();
</script>

<section
  class="flex min-w-0 flex-col gap-2.5 rounded-xl border border-line bg-surface px-5 py-4 {wide ? 'lg:col-span-2' : ''}"
  aria-label={title}
  data-testid="overview-card-{name}"
>
  <div class="flex flex-wrap items-baseline justify-between gap-2">
    <h2 class="m-0 text-[15px] font-semibold text-fg">{title}</h2>
    {#if note}<span class="text-[12px] text-fg-3">{note}</span>{/if}
    {#if link}<a class="text-[12px] text-accent no-underline" href={link.href}>{link.label}</a>{/if}
  </div>
  {@render children()}
</section>

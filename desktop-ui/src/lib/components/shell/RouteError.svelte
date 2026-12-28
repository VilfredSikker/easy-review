<script lang="ts">
  interface Props {
    status: number;
    message: string;
    links: { href: string; text: string }[];
  }
  const { status, message, links }: Props = $props();

  const missing = $derived(status === 404);
</script>

<div class="flex min-h-0 flex-1 flex-col items-center overflow-auto bg-bg p-6 pt-16" role="alert" data-testid="route-error" data-status={status}>
  <div class="flex w-full max-w-[460px] flex-col gap-2.5">
    <h2 class="m-0 text-[15px] font-semibold text-fg">{missing ? "Nothing is at this address" : "This page stopped with an error"}</h2>
    <p class="m-0 text-[12.5px] text-fg-3">
      {missing ? "The link may be out of date." : "Only this page failed. The rest of the app still works, and going back loads the page again."}
    </p>
    {#if message !== "" && !missing}
      <pre class="m-0 max-h-40 overflow-auto rounded-md border border-border bg-surface px-2.5 py-2 font-mono text-[11.5px] whitespace-pre-wrap text-error" data-testid="route-error-detail">{message}</pre>
    {/if}
    <div class="flex flex-wrap gap-1.5 pt-1">
      {#each links as link (link.href)}
        <a class="rounded-md border border-border bg-surface px-2.5 py-1 text-[12.5px] whitespace-nowrap text-fg-2 no-underline hover:bg-hover" href={link.href}>{link.text}</a>
      {/each}
    </div>
  </div>
</div>

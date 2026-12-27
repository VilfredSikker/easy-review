<script lang="ts">
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { resolveActivePrNumber } from "$lib/prUrl";
  import { tourEmptyCopy } from "$lib/tourEmpty";
  import { tourSourceMode } from "$lib/pages/tourPage";

  interface Props {
    kind?: "empty" | "source" | "off";
    diffHref?: string;
    settingsHref?: string;
  }
  const { kind = "empty", diffHref, settingsHref }: Props = $props();

  const snapshot = $derived(pageView.current);
  const copy = $derived(tourEmptyCopy(snapshot?.other_bucket));
  const sourceDiff = $derived(snapshot?.tour?.scope === "pr" ? "PR diff" : "branch diff");
  let generating = $state(false);

  async function generate() {
    generating = true;
    try {
      await app.cmd("generate_tour");
    } finally {
      generating = false;
    }
  }

  async function switchViews(to: "pr" | "branch") {
    const prNumber = resolveActivePrNumber(snapshot);
    await app.cmd("set_mode", to === "pr" ? { mode: "pr_diff", prNumber } : { mode: "branch" });
  }

  function showSource() {
    void app.cmd("set_mode", tourSourceMode(snapshot, resolveActivePrNumber(snapshot)));
  }

  const btn =
    "inline-flex h-7 items-center rounded-[7px] border px-3 text-[12.5px] font-medium disabled:cursor-default disabled:opacity-60";
  const primary = `${btn} border-transparent bg-accent text-on-accent hover:bg-accent-hover`;
  const secondary = `${btn} border-transparent text-fg-2 hover:bg-hover hover:text-fg`;
</script>

<div class="flex-1 min-w-0 min-h-0 grid place-items-center bg-bg p-6 text-center" data-testid="tour-{kind}">
  <div class="grid justify-items-center gap-3.5">
    {#if kind === "off"}
      <div>
        <b class="text-[14px] font-semibold text-fg">Tour is off</b>
        <p class="mt-1 max-w-[60ch] text-[13px] leading-relaxed text-fg-3">The Tour view is switched off in Settings. Read the Diff, or switch the Tour back on.</p>
      </div>
      <div class="flex flex-wrap justify-center gap-2">
        {#if diffHref}<a class={primary} href={diffHref}>Go to Diff</a>{/if}
        {#if settingsHref}<a class={secondary} href={settingsHref}>Open Settings</a>{/if}
      </div>
    {:else if kind === "source"}
      <div>
        <b class="text-[14px] font-semibold text-fg">This tour covers the {sourceDiff}</b>
        <p class="mt-1 max-w-[60ch] text-[13px] leading-relaxed text-fg-3">The tab shows {snapshot?.mode ?? "other"} changes. Show the diff the tour was written for to read it.</p>
      </div>
      <div class="flex flex-wrap justify-center gap-2">
        <button type="button" class={primary} onclick={showSource}>
          Show the {sourceDiff}
        </button>
      </div>
    {:else}
      <div>
        <b class="text-[14px] font-semibold text-fg">{copy.title}</b>
        <p class="mt-1 max-w-[60ch] text-[13px] leading-relaxed text-fg-3">{copy.body}</p>
      </div>
      <div class="flex flex-wrap justify-center gap-2">
        <button type="button" class={primary} disabled={generating} onclick={() => void generate()}>
          {generating ? "Generating…" : "Generate tour"}
        </button>
        {#if copy.switchTo}
          {@const to = copy.switchTo}
          <button type="button" class={secondary} onclick={() => void switchViews(to)}>
            {copy.switchLabel}
          </button>
        {:else if diffHref}
          <a class={secondary} href={diffHref}>Go to Diff</a>
        {/if}
      </div>
    {/if}
  </div>
</div>

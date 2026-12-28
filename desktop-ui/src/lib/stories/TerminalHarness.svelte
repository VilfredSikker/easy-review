<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { Terminal as XTerm } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import "@xterm/xterm/css/xterm.css";
  import { clampGrid } from "$lib/terminalFit";

  interface Props {
    fixture: string;
    showToolbar?: boolean;
    branch?: string;
  }
  const { fixture, showToolbar = false, branch = "main" }: Props = $props();

  let el = $state<HTMLDivElement | null>(null);
  let term: XTerm | null = null;
  let obs: ResizeObserver | null = null;

  onMount(() => {
    if (!el) return;
    term = new XTerm({
      fontFamily: '"JetBrains Mono", ui-monospace, monospace',
      fontSize: 13,
      lineHeight: 1.2,
      cursorBlink: true,
      theme: { background: "#0e0e0e", foreground: "#e6e6e6", cursor: "#ff6a3d" },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(el);
    const refit = () => {
      const grid = clampGrid(fit.proposeDimensions());
      if (grid && term) term.resize(grid.cols, grid.rows);
      term?.scrollToBottom();
    };
    refit();
    term.write(fixture, () => term?.scrollToBottom());
    obs = new ResizeObserver(refit);
    obs.observe(el);
    void document.fonts.ready.then(refit);
  });

  onDestroy(() => {
    obs?.disconnect();
    term?.dispose();
    term = null;
  });
</script>

<div style="height: 400px; background: #0e0e0e; display: flex; flex-direction: column;">
  {#if showToolbar}
    <div class="h-6 shrink-0 border-b border-hairline bg-ink-870 flex items-center gap-2 px-2 text-[11px] mono">
      <span class="text-fg-3 truncate">{branch}</span>
      <button type="button" class="px-1.5 py-0.5 rounded text-fg-3 hover:bg-hover hover:text-fg">
        Insert: git checkout {branch}
      </button>
      <div class="flex-1"></div>
      <button type="button" class="w-5 h-5 flex items-center justify-center rounded text-fg-3 hover:bg-hover hover:text-fg" aria-label="Close terminal">
        ×
      </button>
    </div>
  {/if}
  <div style="flex: 1; min-height: 0; overflow: hidden; padding: 8px 14px;">
    <div bind:this={el} style="width: 100%; height: 100%; overflow: hidden;"></div>
  </div>
</div>

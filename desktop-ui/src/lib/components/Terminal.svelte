<script lang="ts">
  import { onDestroy } from "svelte";
  import { Terminal as XTerm } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import "@xterm/xterm/css/xterm.css";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { asErError } from "$lib/protocol/client";
  import { terminal } from "$lib/stores/terminal.svelte";
  import { terminalRepoName } from "$lib/stores/terminalTabs";
  import { themeByName, xtermThemeFor } from "$lib/themes";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import { isMenuOwnedKey } from "$lib/menuOwnedKeys";
  import { clampGrid, createGridSender } from "$lib/terminalFit";
  import { checkoutCommand, createAckSender } from "$lib/terminalIo";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";

  interface Props {
    cwd: string;
    visible: boolean;
    refitToken?: number;
  }

  const { cwd, visible, refitToken = 0 }: Props = $props();

  let containerEl = $state<HTMLDivElement | null>(null);
  let term: XTerm | null = null;
  let unlistenOutput: (() => void) | null = null;
  let unlistenExit: (() => void) | null = null;
  let fit: FitAddon | null = null;
  let resizeObs: ResizeObserver | null = null;
  let disposed = false;
  let mountedSessionId = $state<string | null>(null);
  let shell = $state<{ folder: string; checkout: string | null } | null>(null);
  let endedSessionId: string | null = null;
  /** After killSession, block remount until the drawer is hidden and reopened. */
  let sessionEnded = $state(false);
  let spawnFailure = $state<{ sessionId: string; message: string } | null>(null);
  let writeFailed = false;

  const sessionId = $derived(tabsResource.activeKey === null ? null : `tab-${tabsResource.activeKey}`);
  const branch = $derived(pageView.current?.branch ?? "");

  const xtermTheme = $derived(xtermThemeFor(themeByName(sessionResource.theme)));
  $effect(() => {
    if (term) term.options.theme = xtermTheme;
  });

  async function insertCheckoutCommand() {
    const sid = mountedSessionId;
    if (!branch || !sid) return;
    const bytes = Array.from(new TextEncoder().encode(checkoutCommand(branch)));
    await writeToShell(sid, bytes);
    term?.focus();
  }

  async function writeToShell(sid: string, bytes: number[]) {
    const { invoke } = await import("@tauri-apps/api/core");
    try {
      await invoke("terminal_write", { sessionId: sid, bytes });
    } catch {
      if (writeFailed || mountedSessionId !== sid) return;
      writeFailed = true;
      term?.write("\r\n\x1b[2m[session ended. Use End session, then reopen the terminal]\x1b[0m\r\n");
    }
  }

  const PTY_DEBOUNCE_MS = 60;

  const ptySender = createGridSender(async (grid) => {
    const sid = mountedSessionId;
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("terminal_resize", { sessionId: sid, rows: grid.rows, cols: grid.cols });
  }, PTY_DEBOUNCE_MS);

  function bytesToUint8Array(bytes: number[] | Uint8Array): Uint8Array {
    return bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  }

  async function mountTerminal(sid: string) {
    if (term || !containerEl) return;

    const mounted = new XTerm({
      fontFamily: '"JetBrains Mono", ui-monospace, monospace',
      fontSize: 13,
      lineHeight: 1.2,
      cursorBlink: true,
      scrollback: 10000,
      theme: xtermTheme,
    });
    const superseded = () => term !== mounted;
    term = mounted;
    mountedSessionId = sid;
    writeFailed = false;
    if (endedSessionId === sid) endedSessionId = null;

    mounted.attachCustomKeyEventHandler((e) => !isMenuOwnedKey(e));
    fit = new FitAddon();
    mounted.loadAddon(fit);
    mounted.open(containerEl);
    void document.fonts.ready.then(() => {
      if (!disposed) applyResize();
    });

    const { invoke } = await import("@tauri-apps/api/core");
    const { listen } = await import("@tauri-apps/api/event");
    if (superseded()) return;

    const drawn = createAckSender((bytes) => {
      if (!superseded()) invoke("terminal_ack", { sessionId: sid, bytes }).catch(() => {});
    });
    const offOutput = await listen<{ session_id: string; bytes: number[] }>("terminal-output", (event) => {
      if (event.payload.session_id !== sid) return;
      const bytes = bytesToUint8Array(event.payload.bytes);
      mounted.write(bytes, () => drawn(bytes.length));
    });
    if (superseded()) return offOutput();
    unlistenOutput = offOutput;
    const offExit = await listen<{ session_id: string }>("terminal-exit", (event) => {
      if (event.payload.session_id !== sid) return;
      mounted.write("\r\n\x1b[2m[process exited]\x1b[0m\r\n");
    });
    if (superseded()) return offExit();
    unlistenExit = offExit;

    let started: { folder: string; checkout: string | null };
    try {
      started = await invoke("terminal_spawn", { sessionId: sid });
    } catch (e) {
      if (superseded()) return;
      spawnFailure = { sessionId: sid, message: asErError(e).message };
      disposeXterm();
      return;
    }
    if (superseded()) {
      if (mountedSessionId === sid) return;
      const leave = endedSessionId === sid ? "terminal_close" : "terminal_detach";
      return void invoke(leave, { sessionId: sid }).catch(() => {});
    }
    shell = started;
    ptySender.reset();

    const encoder = new TextEncoder();
    mounted.onData((data) => {
      void writeToShell(sid, Array.from(encoder.encode(data)));
    });

    resizeObs = new ResizeObserver(() => applyResize());
    resizeObs.observe(containerEl);
    applyResize();
    if (visible) mounted.focus();
  }

  function applyResize() {
    if (!term || !fit || !containerEl || !visible) return;
    const grid = clampGrid(fit.proposeDimensions());
    if (!grid) return;
    const buf = term.buffer.active;
    const atBottom = buf.viewportY >= buf.baseY;
    if (grid.cols !== term.cols || grid.rows !== term.rows) {
      term.resize(grid.cols, grid.rows);
    }
    if (atBottom) term.scrollToBottom();
    ptySender.push(grid);
  }

  async function detach(sid: string) {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("terminal_detach", { sessionId: sid }).catch(() => {});
  }

  function disposeXterm() {
    if (mountedSessionId) void detach(mountedSessionId);
    if (unlistenOutput) {
      unlistenOutput();
      unlistenOutput = null;
    }
    if (unlistenExit) {
      unlistenExit();
      unlistenExit = null;
    }
    if (resizeObs) {
      resizeObs.disconnect();
      resizeObs = null;
    }
    ptySender.cancel();
    if (term) {
      term.dispose();
      term = null;
    }
    fit = null;
    ptySender.reset();
    mountedSessionId = null;
    shell = null;
  }

  async function killSession() {
    sessionEnded = true;
    const sid = mountedSessionId ?? sessionId;
    endedSessionId = sid;
    disposeXterm();
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("terminal_close", { sessionId: sid });
    } catch {
      /* ignore */
    }
    terminal.open = false;
  }

  $effect(() => {
    if (!visible) {
      sessionEnded = false;
      spawnFailure = null;
    }
  });

  $effect(() => {
    const sid = sessionId;
    if (mountedSessionId && mountedSessionId !== sid && term) {
      void disposeXterm();
    }
    if (sid && visible && containerEl && !term && !sessionEnded && spawnFailure?.sessionId !== sid) {
      void mountTerminal(sid);
    }
  });

  $effect(() => {
    void refitToken;
    if (visible && term) {
      applyResize();
    }
  });

  $effect(() => {
    if (visible && term) {
      applyResize();
      term.focus();
    }
  });

  onDestroy(() => {
    disposed = true;
    disposeXterm();
  });
</script>

<div class="w-full h-full flex flex-col bg-bg overflow-hidden {visible ? '' : 'pointer-events-none'}">
  <div
    class="shrink-0 border-b border-hairline flex items-center gap-0.5 px-2 py-1 text-[12px]"
    role="tablist"
    aria-label="Terminal tabs"
  >
    <span
      class="px-2.5 py-[3px] rounded-md bg-card text-fg truncate max-w-[220px]"
      role="tab"
      aria-selected="true"
    >
      zsh <span class="text-muted">· {terminalRepoName(shell?.folder ?? cwd)}</span>
    </span>
    {#if shell?.checkout && shell.folder !== shell.checkout}
      <span class="text-warning truncate px-2" role="status" title="{shell.folder} → {shell.checkout}">
        Shell is in {shell.folder}, the branch is now in {shell.checkout}. End session to open one there.
      </span>
    {/if}
    <span class="mono text-[11px] text-fg-3 truncate px-2">{branch || "—"}</span>
    <button
      type="button"
      class="mono text-[11px] px-1.5 py-0.5 rounded-md text-fg-3 hover:bg-hover hover:text-fg disabled:opacity-40 disabled:hover:bg-transparent"
      disabled={!branch}
      onclick={insertCheckoutCommand}
      title="Type 'git checkout {branch}' into the terminal (you press Enter)"
    >
      Insert: git checkout {branch}
    </button>
    <div class="flex-1"></div>
    <button
      type="button"
      class="w-6 h-6 flex items-center justify-center rounded-md text-fg-3 hover:bg-hover hover:text-fg"
      onclick={() => void killSession()}
      title="End session (kills shell)"
      aria-label="End session"
    >
      <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6" />
      </svg>
    </button>
    <button
      type="button"
      class="w-6 h-6 flex items-center justify-center rounded-md text-fg-3 hover:bg-hover hover:text-fg"
      onclick={() => terminal.toggle()}
      title="Hide terminal"
      aria-label="Hide terminal"
    >
      <svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5">
        <line x1="18" y1="6" x2="6" y2="18" /><line x1="6" y1="6" x2="18" y2="18" />
      </svg>
    </button>
  </div>
  <div class="relative flex-1 min-h-0 overflow-hidden px-3.5 py-2">
    <div bind:this={containerEl} class="w-full h-full overflow-hidden"></div>
    {#if spawnFailure && spawnFailure.sessionId === sessionId}
      <div class="absolute inset-0 flex flex-col items-center justify-center gap-2 px-6 text-center text-[12px]" role="alert">
        <span class="text-del-fg [overflow-wrap:anywhere]">Failed to start the shell: {spawnFailure.message}</span>
        <button type="button" class="rounded-md bg-card px-2.5 py-1 text-fg hover:bg-hover" onclick={() => (spawnFailure = null)}>Retry</button>
      </div>
    {/if}
  </div>
</div>

<style>
  :global(.xterm) {
    height: 100%;
    width: 100%;
  }
  :global(.xterm-viewport) {
    background-color: transparent !important;
  }
</style>

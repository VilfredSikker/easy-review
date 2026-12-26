import type { ClientInit } from "@sveltejs/kit/hooks";
import { app } from "$lib/stores/app.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import { reviewPage } from "$lib/stores/reviewPage.svelte";
import "$lib/stores/projectsResource.svelte";
import { attachConsole, error as logError, warn as logWarn } from "@tauri-apps/plugin-log";
import { startPerfMonitor } from "$lib/perf/monitor";
import { applyGithubCallLog } from "$lib/githubUsage";
import { formatConsoleArgs } from "$lib/consoleFormat";

reviewPage.registerOverview();

export const init: ClientInit = () => {
  attachConsole().catch(() => {});
  applyGithubCallLog().catch(() => {});

  const origError = console.error.bind(console);
  const origWarn = console.warn.bind(console);
  const pushLogQuietly = (level: "error" | "warn", msg: string) => {
    try {
      app.pushLog(level, "console", msg);
    } catch (e) {
      origError("[console] the log refused an entry", e);
    }
  };
  console.error = (...args: unknown[]) => {
    origError(...args);
    const msg = formatConsoleArgs(args);
    pushLogQuietly("error", msg);
    logError(msg).catch(() => {});
  };
  console.warn = (...args: unknown[]) => {
    origWarn(...args);
    const msg = formatConsoleArgs(args);
    pushLogQuietly("warn", msg);
    logWarn(msg).catch(() => {});
  };

  window.addEventListener("error", (e) => {
    const msg = `${e.message} @ ${e.filename}:${e.lineno}:${e.colno}`;
    app.pushLog("error", "window", msg);
    logError(`[window] ${msg}`).catch(() => {});
  });
  window.addEventListener("unhandledrejection", (e) => {
    const msg = String(e.reason);
    app.pushLog("error", "promise", msg);
    logError(`[promise] ${msg}`).catch(() => {});
  });

  startPerfMonitor({
    context: () => ({
      main_view: app.mainView,
      diff_view: app.diffViewMode,
      page_mode: pageView.current?.mode ?? "none",
    }),
  });
};

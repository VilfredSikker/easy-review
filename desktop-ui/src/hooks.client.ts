import type { ClientInit, HandleClientError } from "@sveltejs/kit/hooks";
import "$lib/stores/projectsResource.svelte";
import { attachConsole, error as logError, warn as logWarn } from "@tauri-apps/plugin-log";
import { applyGithubCallLog } from "$lib/githubUsage";
import { formatConsoleArgs } from "$lib/consoleFormat";
import { installBootLog, type BootLevel } from "$lib/devlog/bootLog";

export const init: ClientInit = () => {
  attachConsole().catch(() => {});
  applyGithubCallLog().catch(() => {});

  const boot = installBootLog((level, text) => {
    (level === "error" ? logError : logWarn)(text).catch(() => {});
  });
  const origError = console.error.bind(console);
  const origWarn = console.warn.bind(console);
  const writeQuietly = (level: BootLevel, source: string, message: string, pluginText?: string) => {
    try {
      boot.write(level, source, message, pluginText);
    } catch (e) {
      origError("[console] the log refused an entry", e);
    }
  };
  console.error = (...args: unknown[]) => {
    origError(...args);
    writeQuietly("error", "console", formatConsoleArgs(args));
  };
  console.warn = (...args: unknown[]) => {
    origWarn(...args);
    writeQuietly("warn", "console", formatConsoleArgs(args));
  };

  window.addEventListener("error", (e) => {
    const msg = `${e.message} @ ${e.filename}:${e.lineno}:${e.colno}`;
    writeQuietly("error", "window", msg, `[window] ${msg}`);
  });
  window.addEventListener("unhandledrejection", (e) => {
    const msg = formatConsoleArgs([e.reason]);
    writeQuietly("error", "promise", msg, `[promise] ${msg}`);
  });
};

export const handleError: HandleClientError = ({ kind, error }) => {
  if (kind !== "unknown") return;
  console.error(error);
  return { message: error instanceof Error ? error.message : String(error) };
};

import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { app } from "./app.svelte";
import { pageView } from "./pageView.svelte";
import { tabsResource } from "./tabsResource.svelte";
import { searchPrefillFromSelection } from "$lib/referenceHighlight";
import { terminal } from "./terminal.svelte";
import { browser } from "./browser.svelte";
import { openPrUrlModal } from "$lib/stores/prUrlModal.svelte";
import { overlay } from "./overlay.svelte";
import { commandPalette } from "./commandPalette.svelte";
import { buildTree, flattenForNav } from "$lib/treeFromPaths";
import { nextFile, prevFile } from "$lib/navigation";
import type { PageView, FileView } from "$lib/pageTypes";
import { openSource, selectedSource } from "$lib/tabCommands";
import { asErError } from "$lib/protocol/client";
import { fileTreeCollapse } from "$lib/stores/fileTreeCollapse.svelte";
import type { DiffListState } from "$lib/diffList/diffListState";
import { rightRail } from "$lib/stores/rightRail.svelte";
import type { Navigator } from "$lib/nav/navigator";
import type { ReviewPageName } from "$lib/nav/routes";
import { leaveRepoHome, showPage, shownRepoProject, shownReviewPage } from "$lib/nav/entryPoints";
import { copyReviewExport } from "./quickExport";
import { arena } from "./arena.svelte";
import { isAppShortcutAction, isMenuOwnedKey, type AppShortcutAction } from "$lib/menuOwnedKeys";

/** Bare digits pick the review page, in the order the shell lists them. */
const REVIEW_PAGE_KEYS: Partial<Record<string, ReviewPageName>> = { "1": "overview", "2": "tour", "3": "diff" };

function openExportReviewView(nav: Navigator): void {
  void showPage(nav, "export");
  if (browser.layout === "fullscreen") void browser.setLayout("hidden");
}

let dismissAnnotationStrip: (() => void) | null = null;

export function registerAnnotationStripDismiss(fn: (() => void) | null): void {
  dismissAnnotationStrip = fn;
}

let repoEscape: (() => boolean) | null = null;

export function registerRepoEscape(fn: (() => boolean) | null): void {
  repoEscape = fn;
}

function blurActiveField(): boolean {
  const el = document.activeElement as HTMLElement | null;
  if (!el) return false;
  const tag = el.tagName;
  if (["INPUT", "TEXTAREA", "SELECT"].includes(tag) || el.isContentEditable) {
    el.blur();
    return true;
  }
  return false;
}

/**
 * Cmd+F prefill: the diff's active text selection (first line, trimmed,
 * length-capped — see `searchPrefillFromSelection`). Only selections inside
 * the diff scroll viewport (`.vscroll`) qualify; selections in side panels,
 * comments, or inputs fall back to the identifier-highlight prefill.
 */
function diffSelectionPrefill(): string | null {
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) return null;
  const node = sel.getRangeAt(0).commonAncestorContainer;
  const el = node instanceof Element ? node : node.parentElement;
  if (!el?.closest(".vscroll")) return null;
  return searchPrefillFromSelection(sel.toString());
}

function focusInput(selector: string) {
  const el = document.querySelector<HTMLInputElement>(selector);
  if (el) {
    el.focus();
    el.select();
  }
}

function focusSidebarSearchOrFileFilter() {
  const sidebarInput = document.querySelector<HTMLInputElement>("[data-left-sidebar-search-input]");
  if (sidebarInput) {
    sidebarInput.focus();
    sidebarInput.select();
    return;
  }
  focusInput('input[placeholder^="Filter files"]');
}

function togglePanelForKey(e: KeyboardEvent): boolean {
  if (e.key === "[" || e.code === "BracketLeft") {
    app.togglePanel("left");
    e.preventDefault();
    return true;
  }
  if (e.key === "]" || e.code === "BracketRight") {
    rightRail.toggle();
    e.preventDefault();
    return true;
  }
  if (e.key === "\\" || e.code === "Backslash") {
    app.togglePanel("tree");
    e.preventDefault();
    return true;
  }
  return false;
}

type FileStepView = Pick<PageView, "files" | "selected_file">;

/**
 * The file `j`/`k` select from `order` (paths). The move is the engine's
 * (`navigation.ts`): a selection the order does not hold snaps to its first
 * file, and a path the view lacks is skipped.
 */
export function fileStep(snap: FileStepView, order: readonly string[], direction: 1 | -1): FileView | undefined {
  const byPath = new Map(snap.files.map((f) => [f.path, f]));
  const visible = order.flatMap((path) => byPath.get(path)?.source_index ?? []);
  const cur = snap.files[snap.selected_file]?.source_index ?? -1;
  const move = (direction === 1 ? nextFile : prevFile)(cur, null, visible, []);
  if (move.kind !== "file" && move.kind !== "snap") return undefined;
  return snap.files.find((f) => f.source_index === move.idx);
}

/**
 * Move file selection in visual tree order (not flat `files` order, which is
 * path-sorted from `git diff`). The snapshot's `files` already reflects any
 * active filter, so we build the tree directly from it. The Tour hides the
 * tree and reads in pillar order, so there `j`/`k` follow the column instead.
 */
function moveFile(direction: 1 | -1, diff: DiffListState, page: ReviewPageName | null) {
  const snap = pageView.current;
  if (!snap || snap.files.length === 0) return;
  const tourOrder = page === "tour" ? diff.nav.drawnFilePaths() : [];
  const order =
    tourOrder.length > 0 ? tourOrder : flattenForNav(buildTree(snap.files), fileTreeCollapse.collapsed);
  const next = fileStep(snap, order, direction);
  if (!next) return;
  void app.cmd("select_file", { idx: next.source_index }).then(() => {
    void diff.nav.scrollToFile(next.path);
  });
}

/** `r` toggles reviewed on the file being read, falling back to the selected
 *  one when the reading line sits on a Tour pillar header. */
function toggleReviewedHere(diff: DiffListState) {
  const snap = pageView.current;
  if (!snap) return;
  const path = diff.nav.visibleFilePath() ?? snap.files[snap.selected_file]?.path;
  const file = snap.files.find((f) => f.path === path);
  if (!file) return;
  void app.cmd(file.reviewed ? "unmark_reviewed" : "mark_reviewed", { path: file.path });
}

async function openInVsCode() {
  try {
    const result = await openSource("open_in_vscode", selectedSource(pageView.current));
    if (result.kind === "needs_checkout") {
      app.showToast("info", result.target);
    }
  } catch (e) {
    const message = asErError(e).message;
    app.pushLog("error", "open_in_vscode", message);
    app.showToast("error", `VS Code: ${message}`);
  }
}

interface KeyContext {
  nav: Navigator;
  target: HTMLElement;
  inField: boolean;
  modalOpen: boolean;
  diff: () => DiffListState;
  openTab?: (idx: number) => void;
}

type Shortcut = (e: KeyboardEvent, ctx: KeyContext) => boolean;

const withMod = (e: KeyboardEvent) => e.metaKey || e.ctrlKey;
const isLetter = (e: KeyboardEvent, lower: string) => e.key === lower || e.key === lower.toUpperCase();

function handled(e: KeyboardEvent): true {
  e.preventDefault();
  return true;
}

function handleEscape(e: KeyboardEvent, ctx: KeyContext): boolean {
  if (e.key !== "Escape") return false;
  // Palette owns Escape (blur search, submenu back, or close).
  if (commandPalette.open) return true;
  if (overlay.dismissTopModal()) return handled(e);
  // Esc precedence: usages popover → Cmd+F search bar → diff selection →
  // identifier highlight.
  const { highlight, selection } = ctx.diff();
  if (highlight.popoverOpen) {
    highlight.closePopover();
    return handled(e);
  }
  if (highlight.searchOpen) {
    highlight.closeSearch();
    return handled(e);
  }
  if (selection.active) {
    selection.clear();
    return handled(e);
  }
  if (highlight.active) {
    highlight.clear();
    return handled(e);
  }
  if (dismissAnnotationStrip) {
    dismissAnnotationStrip();
    return handled(e);
  }
  if (browser.annotateMode && browser.layout !== "hidden") {
    void browser.setAnnotateMode(false);
    return handled(e);
  }
  if (blurActiveField()) return handled(e);
  return false;
}

export function runAppShortcut(
  action: AppShortcutAction,
  { nav, inField, modalOpen }: Pick<KeyContext, "nav" | "inField" | "modalOpen">,
): boolean {
  switch (action) {
    case "browser-cycle":
      if (inField && !modalOpen) return false;
      void browser.cycleLayout();
      return true;
    case "browser-fullscreen":
      if (inField) return false;
      void browser.setLayout(browser.layout === "fullscreen" ? "hidden" : "fullscreen");
      return true;
    case "export-review":
      openExportReviewView(nav);
      return true;
  }
}

function isField(el: Element | null): boolean {
  if (el === null) return false;
  return ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName) || (el as HTMLElement).isContentEditable === true;
}

export function runMenuShortcut(nav: Navigator, action: AppShortcutAction): void {
  const inField = document.hasFocus() && isField(document.activeElement);
  runAppShortcut(action, { nav, inField, modalOpen: !!document.querySelector("[data-modal]") });
}

function selectTabByDigit(e: KeyboardEvent, { inField, openTab }: KeyContext): boolean {
  if (!withMod(e) || e.shiftKey || inField || !/^[1-9]$/.test(e.key)) return false;
  const tabIdx = parseInt(e.key, 10) - 1;
  const tabs = tabsResource.tabs;
  if (tabIdx < tabs.length) {
    e.preventDefault();
    if (openTab) openTab(tabIdx);
    else app.cmd("select_tab", { idx: tabIdx });
  }
  return true;
}

/** Checked in order; the first that returns true ends the keydown. */
const GLOBAL_SHORTCUTS: Shortcut[] = [
  isMenuOwnedKey,
  handleEscape,
  (e) => {
    if (!(e.ctrlKey && e.key === "q")) return false;
    getCurrentWindow().close();
    return true;
  },
  // Cmd/Ctrl+K belongs to the command palette.
  (e) => withMod(e) && e.key === "k",
  // Cmd/Ctrl+F opens the diff search bar. preventDefault suppresses the
  // webview's native find UI; works even when focus is in an input (the bar
  // refocuses its own field on open). An active text selection in the diff
  // prefills the query (priority over the identifier-highlight fallback).
  (e, ctx) => {
    if (!withMod(e) || e.shiftKey || !isLetter(e, "f")) return false;
    e.preventDefault();
    e.stopPropagation();
    ctx.diff().highlight.openSearch(diffSelectionPrefill());
    return true;
  },
  (e, ctx) => {
    if (!withMod(e) || !isLetter(e, "b")) return false;
    if (runAppShortcut(e.shiftKey ? "browser-fullscreen" : "browser-cycle", ctx)) e.preventDefault();
    return true;
  },
  (e, ctx) => {
    if (!withMod(e) || !e.shiftKey || !isLetter(e, "e")) return false;
    if (runAppShortcut("export-review", ctx)) e.preventDefault();
    return true;
  },
  (e) => {
    if (!withMod(e) || !e.shiftKey || !isLetter(e, "c")) return false;
    e.preventDefault();
    void copyReviewExport();
    return true;
  },
  (e, { inField }) => {
    if (!withMod(e) || e.shiftKey || e.key !== "o" || inField) return false;
    e.preventDefault();
    app.cmd("open_worktree", {});
    return true;
  },
  (e) => {
    if (!withMod(e) || e.shiftKey || !isLetter(e, "p")) return false;
    e.preventDefault();
    focusSidebarSearchOrFileFilter();
    return true;
  },
  (e, { inField }) => {
    if (!withMod(e) || e.shiftKey || !isLetter(e, "t") || (inField && !terminal.open)) return false;
    e.preventDefault();
    terminal.toggle();
    return true;
  },
  (e, { inField }) => {
    if (!withMod(e) || !e.shiftKey || !isLetter(e, "t") || inField) return false;
    e.preventDefault();
    app.cmd("new_tab");
    return true;
  },
  selectTabByDigit,
  (e) => {
    if (!withMod(e) || !e.shiftKey || !isLetter(e, "o")) return false;
    e.preventDefault();
    openPrUrlModal();
    return true;
  },
  (e, { inField, modalOpen }) => {
    const bare = !inField && !e.ctrlKey && !e.metaKey && !modalOpen;
    return (bare || withMod(e)) && togglePanelForKey(e);
  },
  (e, { target, inField, modalOpen }) => {
    if (e.key !== "`" || inField || modalOpen || target.closest(".xterm")) return false;
    e.preventDefault();
    terminal.toggle();
    return true;
  },
  (e) => {
    if (!withMod(e) || e.shiftKey || !isLetter(e, "r")) return false;
    e.preventDefault();
    app.cmd("force_refresh_diff");
    return true;
  },
];

function repoHomeKey(e: KeyboardEvent, nav: Navigator) {
  if (e.key !== "Escape" || app.showEmptyState) return;
  e.preventDefault();
  if (!repoEscape?.()) void leaveRepoHome(nav);
}

function handleBareKey(e: KeyboardEvent, nav: Navigator, diff: () => DiffListState) {
  // The arena is a full-window overlay with its own j/k; the review under it is hidden.
  if (arena.overlayOpen) return;
  const page = REVIEW_PAGE_KEYS[e.key];
  if (page && nav.pageAvailable(page)) {
    e.preventDefault();
    void showPage(nav, page);
    return;
  }
  if (shownRepoProject(nav.current) !== null) {
    repoHomeKey(e, nav);
    return;
  }
  // The Inbox page binds its own j/k/u/Enter; diff keys would act on a hidden diff.
  const route = nav.current;
  if (route?.to === "inbox" || route?.to === "log") return;
  const shown = shownReviewPage(route);
  switch (e.key) {
    case "j":
      moveFile(1, diff(), shown);
      break;
    case "k":
      moveFile(-1, diff(), shown);
      break;
    case "/":
      e.preventDefault();
      focusInput('input[placeholder^="Filter files"]');
      break;
    case "d":
      e.preventDefault();
      app.toggleDiffViewMode();
      break;
    case "r":
      // Tour and Diff only: the Overview lists files but reads none.
      if (shown === "tour" || shown === "diff") {
        e.preventDefault();
        toggleReviewedHere(diff());
      }
      break;
    case "R":
      app.cmd("refresh_diff");
      break;
    case "e":
      void openInVsCode();
      break;
  }
}

function listenMenuShortcuts(nav: Navigator): void {
  const channel = new Channel<string>();
  channel.onmessage = (action) => {
    if (isAppShortcutAction(action)) runMenuShortcut(nav, action);
  };
  invoke("app_shortcuts_listen", { onPick: channel }).catch(() => {});
}

export function initKeyboard(deps: {
  nav: Navigator;
  activeDiff: () => DiffListState;
  openTab?: (idx: number) => void;
}): () => void {
  listenMenuShortcuts(deps.nav);
  function handler(e: KeyboardEvent) {
    const target = e.target as HTMLElement;
    const inField =
      ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) ||
      target.isContentEditable;
    const inTerminal = !!target.closest(".xterm");
    const modalOpen = !!document.querySelector("[data-modal]");

    if (inTerminal) {
      const isToggleTerminal = withMod(e) && !e.shiftKey && isLetter(e, "t");
      if (!isToggleTerminal) return;
    }

    const ctx = { nav: deps.nav, target, inField, modalOpen, diff: deps.activeDiff, openTab: deps.openTab };
    for (const shortcut of GLOBAL_SHORTCUTS) {
      if (shortcut(e, ctx)) return;
    }

    if (inField) return;
    if (document.querySelector("[data-modal]")) return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    handleBareKey(e, deps.nav, deps.activeDiff);
  }

  window.addEventListener("keydown", handler, { capture: true });
  return () => window.removeEventListener("keydown", handler, { capture: true });
}

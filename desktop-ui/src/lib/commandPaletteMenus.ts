// The palette's non-AI menus: Actions, Navigate, View & Layout, PR and Files.
// The AI menu stays in CommandPalette.svelte because it drives the palette's
// own provider picker and reviewer view.

import { app } from "$lib/stores/app.svelte";
import { runPerfToggle, windowPerfHook } from "$lib/perf/monitor";
import { pageView } from "$lib/stores/pageView.svelte";
import { tabsResource } from "$lib/stores/tabsResource.svelte";
import { arena } from "$lib/stores/arena.svelte";
import { browser } from "$lib/stores/browser.svelte";
import type { DiffListState } from "$lib/diffList/diffListState";
import { exportOptions } from "$lib/stores/exportOptions.svelte";
import { inboxResource } from "$lib/stores/inboxResource.svelte";
import { openPrUrlModal } from "$lib/stores/prUrlModal.svelte";
import { reviewPage, type ReviewPage } from "$lib/stores/reviewPage.svelte";
import { terminal } from "$lib/stores/terminal.svelte";
import { copyToClipboard } from "$lib/clipboard";
import { githubCallLogOn, githubUsageReport, toggleGithubCallLog } from "$lib/githubUsage";
import { asErError } from "$lib/protocol/client";
import { exportReviewToFile } from "$lib/stores/quickExport";
import { openSource, selectedSource } from "$lib/tabCommands";
import { resolveContextIdentity } from "$lib/contextIdentity";
import { resolveActivePrNumber, resolveActivePrUrl } from "$lib/prUrl";
import { resolveTabRoot } from "$lib/resolveTabRoot";
import { sidebarProjects } from "$lib/sidebarReads";
import { sourceToggleState } from "$lib/sourceToggle";
import { openPagePreview } from "$lib/pages/previewNav";
import { recentPrs, type PaletteGroup } from "$lib/commandPaletteView";
import {
  copyBranchName,
  copyPrLink,
  copyWorktreePath,
  openListedPr,
  openPrLink,
  revealWorktree,
} from "$lib/paletteQuickActions";
import type { PageView, TabSummary } from "$lib/pageTypes";

export interface CommandItem {
  id: string;
  label: string;
  description?: string;
  group: PaletteGroup;
  kbd?: string;
  run: () => void;
  /** Files rows show the basename and keep the full path for matching. */
  file?: { path: string; additions: number; deletions: number };
  submenuItems?: CommandItem[];
  view?: "reviewers";
}

export interface PaletteRunners {
  /** Close, let the palette paint away, then run an IPC-heavy action. */
  dismissAndRun: (fn: () => unknown) => void;
  dismissLocal: (fn: () => void) => void;
  activeDiff: () => DiffListState;
}

function activeTabOf(): TabSummary | undefined {
  return tabsResource.activeTab ?? undefined;
}

function openExportReviewView() {
  app.setMainView("export-review");
  if (browser.layout === "fullscreen") void browser.setLayout("hidden");
}

function openLogView() {
  app.setMainView("log");
  if (browser.layout === "fullscreen") void browser.setLayout("hidden");
}

function showRepoHome(projectId: string) {
  app.showEmptyState = false;
  app.view.openRepo(projectId);
  if (browser.layout === "fullscreen") void browser.setLayout("hidden");
}

function repoHomeItems(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  const projects = sidebarProjects(snapshot);
  if (projects.length === 0) return [];
  const run = (id: string) => () => r.dismissLocal(() => showRepoHome(id));
  const item: CommandItem = { id: "open-repo-home", label: "Repo home", group: "Navigate", run: () => {} };
  if (projects.length === 1) return [{ ...item, description: projects[0].name, run: run(projects[0].id) }];
  return [
    {
      ...item,
      description: "choose a project",
      submenuItems: [...projects]
        .sort((a, b) => Number(b.is_active) - Number(a.is_active))
        .map((project) => ({
          id: `repo-home-${project.id}`,
          label: project.name,
          group: "Navigate" as const,
          run: run(project.id),
        })),
    },
  ];
}

function exportItems(r: PaletteRunners): CommandItem[] {
  return [
    {
      id: "quick-copy-export",
      label: "Quick copy export",
      description: "markdown with your saved options",
      group: "Actions",
      kbd: "c",
      run: () => r.dismissAndRun(() => exportOptions.quickCopy()),
    },
    {
      id: "export-review-copy",
      label: "Export review",
      description: "choose what to include",
      group: "Actions",
      kbd: "⌘⇧E",
      run: () => r.dismissLocal(openExportReviewView),
    },
    {
      id: "export-review-file",
      label: "Export review to file",
      description: "Write markdown export of the current review",
      group: "Actions",
      run: () => r.dismissAndRun(exportReviewToFile),
    },
  ];
}

/** Copy branch / worktree path / reveal: the branch context bar's quick actions. */
function checkoutItems(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  const branch = resolveContextIdentity(snapshot).branch;
  // Remote PR tabs have no local checkout, so there is no path to offer.
  const worktree = resolveTabRoot(snapshot, activeTabOf()) || null;
  const items: CommandItem[] = [];
  if (branch) {
    items.push({
      id: "copy-branch",
      label: "Copy branch name",
      description: branch,
      group: "Actions",
      kbd: "b",
      run: () => r.dismissAndRun(() => copyBranchName(branch)),
    });
  }
  if (worktree) {
    items.push(
      {
        id: "copy-worktree-path",
        label: "Copy worktree path",
        description: worktree,
        group: "Actions",
        kbd: "w",
        run: () => r.dismissAndRun(() => copyWorktreePath(worktree)),
      },
      {
        id: "reveal-worktree",
        label: "Reveal worktree in Finder",
        group: "Actions",
        kbd: "f",
        run: () => r.dismissAndRun(() => revealWorktree(worktree)),
      },
    );
  }
  return items;
}

function logItems(r: PaletteRunners): CommandItem[] {
  return [
    {
      id: "copy-logs",
      label: `Copy logs to clipboard (${app.logs.length})`,
      description: "All captured errors & warnings since launch",
      group: "Actions",
      run: () => r.dismissLocal(() => {
        const text = app.dumpLogs() || "(no logs)";
        void copyToClipboard(text)
          .then(() => app.pushLog("info", "clipboard", `Copied ${text.length} chars`))
          .catch(() => {});
      }),
    },
    {
      id: "clear-logs",
      label: "Clear logs",
      group: "Actions",
      run: () => r.dismissLocal(() => app.clearLogs()),
    },
    {
      id: "toggle-perf-log",
      label: "Toggle performance log",
      description: "Switch the main-thread stall log on or off; reloads the window",
      group: "Actions",
      run: () =>
        r.dismissLocal(() => runPerfToggle(windowPerfHook(), (message) => app.showToast("error", message))),
    },
    {
      id: "copy-github-usage",
      label: "Copy GitHub usage",
      description: "The gh calls this session made, per shape and caller, with rate-limit samples",
      group: "Actions",
      run: () =>
        r.dismissLocal(() => {
          void githubUsageReport()
            .then((report) => copyToClipboard(report).then(() => app.showToast("success", "GitHub usage copied")))
            .catch((e) => app.showToast("error", `GitHub usage: ${asErError(e).message}`));
        }),
    },
    {
      id: "toggle-github-call-log",
      label: githubCallLogOn() ? "Turn off GitHub call log" : "Turn on GitHub call log",
      description: "Write one line per gh call to the app log file",
      group: "Actions",
      run: () =>
        r.dismissLocal(() => {
          void toggleGithubCallLog()
            .then((on) => app.showToast("info", on ? "GitHub call log on" : "GitHub call log off"))
            .catch((e) => app.showToast("error", `GitHub call log: ${asErError(e).message}`));
        }),
    },
  ];
}

export function actionsMenu(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  return [
    {
      id: "open-in-vscode",
      label: "Open in VS Code",
      description: "Open selected file at current hunk (local checkout only)",
      group: "Actions",
      kbd: "e",
      run: () => r.dismissAndRun(() =>
        openSource("open_in_vscode", selectedSource(pageView.current)).then((res) => {
          if (res.kind === "needs_checkout") app.showToast("info", res.target);
        }).catch((e) => app.showToast("error", `VS Code: ${asErError(e).message}`)),
      ),
    },
    ...exportItems(r),
    ...checkoutItems(snapshot, r),
    {
      id: "open-settings",
      label: "Open settings",
      group: "Actions",
      kbd: ",",
      run: () => r.dismissLocal(() => app.setMainView("settings")),
    },
    ...logItems(r),
  ];
}

const PAGES: { page: ReviewPage; key: string; label: string }[] = [
  { page: "overview", key: "1", label: "Go to Overview" },
  { page: "tour", key: "2", label: "Go to Tour" },
  { page: "diff", key: "3", label: "Go to Diff" },
];

/** Only pages the shell can draw are listed: an unavailable page's key does nothing. */
function pageItems(r: PaletteRunners): CommandItem[] {
  return PAGES.filter(({ page }) => reviewPage.available(page)).map(({ page, key, label }) => ({
    id: `go-${page}`,
    label,
    description: reviewPage.current === page ? "current" : undefined,
    group: "Navigate" as const,
    kbd: key,
    run: () => r.dismissAndRun(() => reviewPage.show(page)),
  }));
}

function previewItems(r: PaletteRunners): CommandItem[] {
  const tab = tabsResource.activeKey;
  if (tab === null) return [];
  return [
    {
      id: "preview-pages",
      label: "Preview new page structure",
      description: "Tour and Diff as their own pages",
      group: "Navigate",
      run: () => r.dismissLocal(() => openPagePreview(tab)),
    },
  ];
}

export function navigateMenu(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  return [
    ...pageItems(r),
    ...previewItems(r),
    ...(reviewPage.current === "tour"
      ? [
          {
            id: "next-pillar",
            label: "Next pillar",
            group: "Navigate" as const,
            run: () => r.dismissLocal(() => void r.activeDiff().nav.scrollToNextPillar()),
          },
        ]
      : []),
    {
      id: "open-inbox",
      label: "Open inbox",
      description: `${inboxResource.unreadCount} unread`,
      group: "Navigate",
      kbd: "i",
      run: () => r.dismissLocal(() => app.setMainView("inbox")),
    },
    {
      id: "open-log",
      label: "Open the Log",
      description: "items and commits in time order",
      group: "Navigate",
      run: () => r.dismissLocal(openLogView),
    },
    ...repoHomeItems(snapshot, r),
    {
      id: "refresh",
      label: "Refresh diff",
      group: "Navigate",
      kbd: "R",
      run: () => r.dismissAndRun(() => app.cmd("refresh_diff")),
    },
    {
      id: "force-refresh",
      label: "Force refresh diff",
      description: "Re-fetch PR head and base from remote",
      group: "Navigate",
      kbd: "⌘R",
      run: () => r.dismissAndRun(() => app.cmd("force_refresh_diff")),
    },
    {
      id: "toggle-terminal",
      label: terminal.open ? "Hide terminal" : "Show terminal",
      description: "bottom drawer at the tab's repo root",
      group: "Navigate",
      kbd: "`",
      run: () => r.dismissLocal(() => terminal.toggle()),
    },
  ];
}

/**
 * The Local Branch | PR Diff switch as one row naming the side it goes to.
 * A tour attached to the PR diff counts as PR, as in the toggle (ADR 0025).
 */
function sourceItem(snapshot: PageView | null, r: PaletteRunners): CommandItem | null {
  const tab = activeTabOf();
  if (!snapshot || !tab) return null;
  const prNumber = resolveActivePrNumber(snapshot);
  const toggle = sourceToggleState({
    prNumber,
    tabKind: tab.kind,
    localBranchCheckedOut: snapshot.local_branch_checked_out,
  });
  const prActive = snapshot.mode === "pr" || (snapshot.mode === "tour" && snapshot.tour?.scope === "pr");
  const available = prActive ? toggle.localAvailable : toggle.prAvailable;
  const reason = prActive ? toggle.localReason : toggle.prReason;
  return {
    id: "switch-source",
    label: prActive ? "Switch to Local Branch" : "Switch to PR Diff",
    description: reason ?? undefined,
    group: "View & Layout",
    kbd: "l",
    run: () => {
      if (!available) return;
      r.dismissAndRun(() =>
        app.cmd("set_mode", prActive ? { mode: "branch" } : { mode: "pr_diff", prNumber }),
      );
    },
  };
}

export function viewMenu(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  const items: CommandItem[] = [
    {
      id: "toggle-diff-view-mode",
      label: "Toggle diff view (unified/split)",
      description: `Currently: ${app.diffViewMode}`,
      group: "View & Layout",
      kbd: "d",
      run: () => r.dismissLocal(() => app.toggleDiffViewMode()),
    },
    {
      id: "open-browser-view",
      label: browser.open ? "Cycle browser layout" : "Open browser (split)",
      description: "Per-tab embedded browser — ⌘B cycles hidden → split → fullscreen",
      group: "View & Layout",
      kbd: "⌘B",
      run: () => r.dismissLocal(() => {
        void (browser.open ? browser.cycleLayout() : browser.setLayout("split"));
      }),
    },
    {
      id: "toggle-left",
      label: "Toggle left panel",
      group: "View & Layout",
      kbd: "[",
      run: () => r.dismissLocal(() => app.togglePanel("left")),
    },
    {
      id: "toggle-tree",
      label: "Toggle file tree",
      group: "View & Layout",
      kbd: "\\",
      run: () => r.dismissLocal(() => app.togglePanel("tree")),
    },
    {
      id: "toggle-right",
      label: "Toggle right panel",
      description: "findings and risks",
      group: "View & Layout",
      kbd: "]",
      run: () => r.dismissLocal(() => app.togglePanel("right")),
    },
  ];
  const source = sourceItem(snapshot, r);
  if (source) items.push(source);
  return items;
}

function prLinkItems(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  const url = resolveActivePrUrl(snapshot);
  if (!url) return [];
  const prNumber = resolveActivePrNumber(snapshot);
  const which = prNumber != null ? `#${prNumber}` : "this PR";
  return [
    {
      id: "copy-pr-link",
      label: "Copy PR link",
      description: which,
      group: "PR",
      kbd: "c",
      run: () => r.dismissAndRun(() => copyPrLink(url)),
    },
    {
      id: "open-pr-link",
      label: "Open PR on GitHub",
      description: `${which} in the browser`,
      group: "PR",
      kbd: "o",
      run: () => r.dismissAndRun(() => openPrLink(url)),
    },
  ];
}

function recentPrItems(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  const current = {
    projectId: sidebarProjects(snapshot).find((p) => p.is_active)?.id ?? null,
    prNumber: resolveActivePrNumber(snapshot),
  };
  return recentPrs(sidebarProjects(snapshot), current).map(({ project, pr }) => ({
    id: `recent-pr-${project.id}-${pr.number}`,
    label: `#${pr.number} ${pr.title}`,
    description: project.name,
    group: "PR" as const,
    run: () => r.dismissAndRun(() => openListedPr(project, pr)),
  }));
}

export function prMenu(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  return [
    {
      id: "open-pr-url",
      label: "Open PR by URL",
      description: "Paste a GitHub PR link to open it",
      group: "PR",
      kbd: "⌘⇧O",
      run: () => r.dismissLocal(() => openPrUrlModal()),
    },
    ...prLinkItems(snapshot, r),
    {
      id: "pr-open-arena",
      label: "Open AI review arena",
      description: "several reviewers, judged against each other",
      group: "PR",
      kbd: "a",
      run: () => r.dismissLocal(() => arena.openLauncher()),
    },
    ...recentPrItems(snapshot, r),
  ];
}

export function filesMenu(snapshot: PageView | null, r: PaletteRunners): CommandItem[] {
  return (snapshot?.files ?? []).map((file) => ({
    id: `file-${file.path}`,
    label: file.path,
    group: "Files in this diff" as const,
    file: { path: file.path, additions: file.additions, deletions: file.deletions },
    run: () => r.dismissAndRun(() => {
      // Mirror FileTree.jumpToFile: select + scroll the flat diff to the file.
      void r.activeDiff().nav.scrollToFile(file.path);
      return app.cmd("select_file", { idx: file.source_index });
    }),
  }));
}


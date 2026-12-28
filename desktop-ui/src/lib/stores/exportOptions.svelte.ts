import { copyToClipboard } from "$lib/clipboard";
import {
  buildExportOpts,
  collectExportItems,
  countExportedItems,
  exportFailedText,
  exportTabKey,
  markdownLineCount,
  parseExportPrefs,
  pickedItemIds,
  type ExportCategory,
  type ExportOpts,
  type ExportPrefs,
} from "$lib/exportOptions";
import { exportReview } from "$lib/tabCommands";
import { app } from "./app.svelte";
import { pageView } from "./pageView.svelte";
import { bestEffort } from "./bestEffort";

export const EXPORT_PREFS_KEY = "exportOptions";

const NO_EXCLUSIONS: ReadonlySet<string> = new Set();

function loadPrefs(): ExportPrefs {
  try {
    return parseExportPrefs(typeof localStorage === "undefined" ? null : localStorage.getItem(EXPORT_PREFS_KEY));
  } catch {
    return parseExportPrefs(null);
  }
}

// ADR 0178
function persistPrefs(prefs: ExportPrefs) {
  bestEffort(() => localStorage.setItem(EXPORT_PREFS_KEY, JSON.stringify(prefs)));
}

class ExportOptionsStore {
  prefs = $state<ExportPrefs>(loadPrefs());
  private excludedByTab = $state<Record<string, ReadonlySet<string>>>({});

  readonly items = $derived(collectExportItems(pageView.current?.ai));
  readonly excluded = $derived(this.excludedByTab[exportTabKey(pageView.current)] ?? NO_EXCLUSIONS);
  readonly current: ExportOpts = $derived(buildExportOpts(this.prefs, this.items, this.excluded));
  readonly pickedIds: string[] = $derived(pickedItemIds(this.prefs, this.items, this.excluded));
  private rendered = $state<{ key: string; body: string } | null>(null);
  private readonly renderKey = $derived(JSON.stringify([exportTabKey(pageView.current), this.current]));
  readonly itemCount: number | null = $derived(
    this.rendered?.key === this.renderKey ? countExportedItems(this.rendered.body) : null,
  );

  async render(): Promise<string> {
    const key = this.renderKey;
    const body = await exportReview(this.current);
    this.rendered = { key, body };
    return body;
  }

  toggleCategory(key: ExportCategory) {
    this.prefs = { ...this.prefs, include: { ...this.prefs.include, [key]: !this.prefs.include[key] } };
    persistPrefs(this.prefs);
  }

  toggleOnlyUnresolved() {
    this.prefs = { ...this.prefs, onlyUnresolved: !this.prefs.onlyUnresolved };
    persistPrefs(this.prefs);
  }

  isExcluded(id: string): boolean {
    return this.excluded.has(id);
  }

  toggleItem(id: string) {
    const key = exportTabKey(pageView.current);
    const ids = [...this.excluded];
    const next = this.excluded.has(id) ? ids.filter((x) => x !== id) : [...ids, id];
    this.excludedByTab = { ...this.excludedByTab, [key]: new Set(next) };
  }

  async quickCopy(): Promise<void> {
    try {
      const body = await this.render();
      await copyToClipboard(body);
      const count = countExportedItems(body);
      app.showToast("success", `Export copied · ${count} items, ${markdownLineCount(body)} lines of markdown`);
    } catch (e) {
      app.showToast("error", exportFailedText(e));
    }
  }
}

export const exportOptions = new ExportOptionsStore();

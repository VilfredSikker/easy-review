import { untrack } from "svelte";
import { toggled, withAll, without } from "$lib/immutableSet";

/** Per-file diff body collapse in the flat diff view (keyed by file path). */
let collapsed = $state<ReadonlySet<string>>(new Set());
/** Bumped on every mutation so derived models reliably re-run. */
let revision = $state(0);

function commit(next: ReadonlySet<string>) {
  collapsed = next;
  revision++;
}

function isCollapsed(filePath: string): boolean {
  return collapsed.has(filePath);
}

function toggle(filePath: string) {
  untrack(() => commit(toggled(collapsed, filePath)));
}

function collapse(filePath: string) {
  untrack(() => {
    if (collapsed.has(filePath)) return;
    commit(withAll(collapsed, [filePath]));
  });
}

function expand(filePath: string) {
  untrack(() => {
    if (!collapsed.has(filePath)) return;
    commit(without(collapsed, [filePath]));
  });
}

function collapseAll(paths: readonly string[]) {
  untrack(() => {
    if (paths.length === 0) return;
    commit(withAll(collapsed, paths));
  });
}

function expandAll() {
  untrack(() => {
    if (collapsed.size === 0) return;
    commit(new Set());
  });
}

function clear() {
  untrack(() => {
    if (collapsed.size === 0) return;
    commit(new Set());
  });
}

export const diffFileCollapse = {
  get collapsed() {
    return collapsed;
  },
  get revision() {
    return revision;
  },
  isCollapsed,
  toggle,
  collapse,
  expand,
  collapseAll,
  expandAll,
  clear,
};

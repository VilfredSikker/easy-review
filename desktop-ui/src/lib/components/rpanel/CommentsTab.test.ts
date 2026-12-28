import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const src = readFileSync(join(here, "CommentsTab.svelte"), "utf8");
const filters = readFileSync(join(here, "panelFilters.svelte.ts"), "utf8");

describe("CommentsTab status filter", () => {
  it("draws a chip per status beside the kind chips", () => {
    expect(src).toContain("{#each STATUS_FILTERS as filter (filter.id)}");
    expect(src).toContain("rightPanelFilters.setStatus(filter.id)");
    expect(src).toContain("{filter.label} {statuses[filter.id]}");
  });

  it("lists and counts the threads the status leaves, crossing the two filters", () => {
    expect(src).toContain("const shown = $derived(byStatus(threads, rightPanelFilters.status));");
    expect(src).toContain("const counts = $derived(kindCounts(shown));");
    expect(src).toContain("const statuses = $derived(statusCounts(byKind(threads, rightPanelFilters.kind)));");
    expect(src).toContain("commentRows(shown, rightPanelFilters.kind, fileOrder)");
  });

  it("copies the list on screen through the tested options", () => {
    expect(src).toContain("quickCopyOpts(rightPanelFilters.kind, rightPanelFilters.status, rows)");
    expect(src).toContain('{#if rightPanelFilters.kind === "all" && rightPanelFilters.status === "all"}');
    expect(src).toContain("{STATUS_EMPTY[rightPanelFilters.status]}");
  });

  it("marks a row whose own lines changed since", () => {
    expect(src).toContain('{:else if threadStatus(thread) === "changed_since"}');
  });

  it("keeps the status for the session only, like the severity tile", () => {
    expect(filters).toContain('status = $state<StatusFilter>("all");');
    expect(filters.match(/localStorage\.setItem/g) ?? []).toHaveLength(1);
  });
});

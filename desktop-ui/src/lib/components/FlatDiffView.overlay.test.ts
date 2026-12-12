import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const src = readFileSync(join(here, "FlatDiffView.svelte"), "utf8");

function effectContaining(needle: string): string {
  const at = src.indexOf(needle);
  expect(at).toBeGreaterThan(-1);
  const start = src.lastIndexOf("$effect(() => {", at);
  const end = src.indexOf("\n  });", at);
  expect(start).toBeGreaterThan(-1);
  expect(src.slice(start, at)).not.toContain("\n  }");
  expect(end).toBeGreaterThan(at);
  return src.slice(start, end);
}

describe("FlatDiffView span overlay call sites", () => {
  it("clears the overlay once, in the effect that fires on a tab, branch or mode change", () => {
    expect(src.match(/_spanOverlay\.clear\(\)/g)?.length).toBe(1);
    const effect = effectContaining("_spanOverlay.clear()");
    const call = effect.indexOf("\n    _spanOverlay.clear();\n");
    expect(call).toBeGreaterThan(effect.indexOf("\n    if (lastViewKey === snapshotKey) return;\n"));
    expect(effect).toContain("if (lastViewKey === snapshotKey) return;");
    expect(effect).toContain("_spansAppliedKeys.clear();");
    expect(effect).toContain("lastViewKey = snapshotKey;");
  });

  it("builds the view key from tab, mode, base and branch", () => {
    for (const field of ["active_tab", "mode", "base", "branch"]) {
      expect(src).toContain("snapshot." + field);
    }
    expect(src).toMatch(/const snapshotKey = \$derived\(\s*snapshot \? `/);
  });

  it("prunes the overlay once, to the paths in snapshot.files", () => {
    expect(src.match(/_spanOverlay\.prune\(/g)?.length).toBe(1);
    const effect = effectContaining("_spanOverlay.prune(");
    expect(effect).toContain('const list = snapshot?.files ?? [];');
    expect(effect).toContain("\n    _spanOverlay.prune(new Set(list.map((f) => f.path)));\n");
    expect(effect).toContain("_lastSnapshotRef = snapshot;");
  });
});

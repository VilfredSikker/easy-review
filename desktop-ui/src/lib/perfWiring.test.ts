import { afterEach, describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { restoreProfileSwitch, useProfileSwitch } from "./perf/testSupport";
import { perfState } from "./perf/recorder";
import { logMount } from "./viewSwitchProfile";

afterEach(restoreProfileSwitch);

const read = (rel: string) => readFileSync(new URL(rel, import.meta.url), "utf8");

describe("perf wiring", () => {
  it("records mount marks in dev without the profile log group", () => {
    const env = import.meta.env as Record<string, unknown>;
    const prev = env.DEV;
    env.DEV = true;
    try {
      useProfileSwitch("1");
      logMount("file_tree_mount", performance.now());
      expect(perfState.aggregator.summary(performance.now()).map((r) => r.kind)).toContain("file_tree_mount");
    } finally {
      if (prev === undefined) delete env.DEV;
      else env.DEV = prev;
    }
  });

  it("reports page_view_rebuild changes as a count", () => {
    expect(read("./stores/pageView.svelte.ts")).toContain("changed: changed.length");
  });

  it("starts the monitor in the root layout with the route and page mode in the stall context", () => {
    const layout = read("../routes/+layout.svelte");
    expect(layout).toContain("startPerfMonitor({");
    expect(layout).toContain('route: nav.current?.to ?? "none"');
    expect(layout).toContain("page_mode: pageView.current?.mode");
    expect(read("../hooks.client.ts")).not.toContain("startPerfMonitor");
  });

  it("registers the palette command through runPerfToggle", () => {
    const menus = read("./commandPaletteMenus.ts");
    expect(menus).toContain('label: "Toggle performance log"');
    expect(menus).toContain("runPerfToggle(windowPerfHook()");
  });

  it("starts dev logging from the root layout", () => {
    expect(read("../routes/+layout.svelte")).toContain("initDevLog");
  });
});

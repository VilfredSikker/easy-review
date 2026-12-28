import { describe, expect, it } from "bun:test";
import { applyGithubCallLog, githubCallLogOn, githubUsageReport, toggleGithubCallLog, type GithubUsageDeps } from "./githubUsage";

function deps(stored: string | null = null) {
  const values = new Map<string, string>();
  if (stored !== null) values.set("erGithubCallLog", stored);
  const sent: Array<[string, Record<string, unknown> | undefined]> = [];
  const d: GithubUsageDeps = {
    invoke: (<T,>(command: string, args?: Record<string, unknown>) => {
      sent.push([command, args]);
      return Promise.resolve((command === "github_usage_report" ? '{"top_shapes":[]}' : undefined) as T);
    }) as GithubUsageDeps["invoke"],
    storage: {
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => void values.set(key, value),
    },
  };
  return { d, sent, values };
}

describe("GitHub call log switch", () => {
  it("is off by default and tells the backend nothing at start", async () => {
    const { d, sent } = deps();
    expect(githubCallLogOn(d)).toBe(false);
    await applyGithubCallLog(d);
    expect(sent).toEqual([]);
  });

  it("turns the backend log on at start when it was left on", async () => {
    const { d, sent } = deps("1");
    await applyGithubCallLog(d);
    expect(sent).toEqual([["set_github_call_log", { on: true }]]);
  });

  it("toggles, persists and tells the backend", async () => {
    const { d, sent, values } = deps();
    expect(await toggleGithubCallLog(d)).toBe(true);
    expect(values.get("erGithubCallLog")).toBe("1");
    expect(await toggleGithubCallLog(d)).toBe(false);
    expect(values.get("erGithubCallLog")).toBe("0");
    expect(sent).toEqual([
      ["set_github_call_log", { on: true }],
      ["set_github_call_log", { on: false }],
    ]);
  });

  it("reads the usage report from the backend", async () => {
    const { d, sent } = deps();
    expect(await githubUsageReport(d)).toBe('{"top_shapes":[]}');
    expect(sent).toEqual([["github_usage_report", undefined]]);
  });
});

describe("GitHub usage palette entries", () => {
  it("sit with the performance log toggle", async () => {
    const { readFileSync } = await import("node:fs");
    const menus = readFileSync(new URL("./commandPaletteMenus.ts", import.meta.url), "utf8");
    expect(menus).toContain('label: "Copy GitHub usage"');
    expect(menus).toContain("toggleGithubCallLog()");
    expect(menus.indexOf("toggle-perf-log")).toBeLessThan(menus.indexOf("copy-github-usage"));
  });
});

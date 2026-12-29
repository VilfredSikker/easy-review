import { describe, expect, it } from "bun:test";
import type { ProjectView } from "$lib/pageTypes";
import {
  IGNORE_SUGGESTIONS,
  displayPath,
  displayRemote,
  globProblem,
  ignoreSuggestions,
  literalGlobWarning,
  pickedProject,
  projectFacts,
  projectLocation,
  projectOptionLabel,
  saveTracker,
  type SaveState,
  sizeLimitCommit,
  stepProject,
} from "./projectSettings";

const project = (id: string, over: Partial<ProjectView> = {}): ProjectView =>
  ({ id, name: id, root_path: `/Users/dev/code/${id}`, remote: null, is_active: false, ...over }) as ProjectView;

const list = [project("alpha"), project("bravo", { is_active: true }), project("charlie")];

describe("pickedProject", () => {
  it("shows the picked project", () => {
    expect(pickedProject(list, "charlie")?.id).toBe("charlie");
  });

  it("opens on the active project when nothing is picked", () => {
    expect(pickedProject(list, null)?.id).toBe("bravo");
  });

  it("falls back to the active project when the pick is gone", () => {
    expect(pickedProject(list, "removed")?.id).toBe("bravo");
  });

  it("falls back to the first project when none is active", () => {
    expect(pickedProject([project("x"), project("y")], "gone")?.id).toBe("x");
  });

  it("is null with no projects", () => {
    expect(pickedProject([], "x")).toBeNull();
  });
});

describe("stepProject", () => {
  it("moves down and up without wrapping", () => {
    expect(stepProject(list, "alpha", "ArrowDown")).toBe("bravo");
    expect(stepProject(list, "charlie", "ArrowDown")).toBe("charlie");
    expect(stepProject(list, "bravo", "ArrowUp")).toBe("alpha");
    expect(stepProject(list, "alpha", "ArrowUp")).toBe("alpha");
  });

  it("jumps to either end", () => {
    expect(stepProject(list, "bravo", "Home")).toBe("alpha");
    expect(stepProject(list, "alpha", "End")).toBe("charlie");
  });

  it("ignores other keys", () => {
    expect(stepProject(list, "alpha", "Enter")).toBeNull();
  });
});

describe("locations", () => {
  it("shortens the home directory", () => {
    expect(displayPath("/Users/dev/code/harbor")).toBe("~/code/harbor");
    expect(displayPath("/home/dev/harbor")).toBe("~/harbor");
    expect(displayPath("/srv/harbor")).toBe("/srv/harbor");
  });

  it("names a GitHub remote by owner and repo", () => {
    expect(displayRemote("git@github.com:northwind/harbor.git")).toBe("northwind/harbor");
    expect(displayRemote("https://github.com/northwind/harbor/")).toBe("northwind/harbor");
    expect(displayRemote("northwind/harbor")).toBe("northwind/harbor");
  });

  it("uses the remote for a remote-only project", () => {
    expect(projectLocation(project("r", { root_path: "", remote: "acme/r" }))).toEqual({
      short: "acme/r",
      full: "acme/r",
      remoteOnly: true,
    });
    expect(projectLocation(project("l")).remoteOnly).toBe(false);
  });
});

describe("projectFacts", () => {
  it("lists only what is set", () => {
    expect(projectFacts(project("a"))).toEqual({ limit: null, ignored: null });
    expect(
      projectFacts(project("a", { remote: "o/a", auto_triage_max_diff_kb: 500, review_ignore_globs: ["*.lock"] })),
    ).toEqual({ limit: "500 KB", ignored: "1 ignored" });
  });

  it("leaves out a limit that cannot apply without a remote", () => {
    expect(projectFacts(project("a", { auto_triage_max_diff_kb: 500 })).limit).toBeNull();
  });

  it("carries the facts into the compact picker's label", () => {
    expect(projectOptionLabel(project("a", { review_ignore_globs: ["x", "y"] }))).toBe("a (2 ignored)");
    expect(projectOptionLabel(project("a"))).toBe("a");
  });
});

describe("ignore patterns", () => {
  it("rejects a pattern already in the list", () => {
    expect(globProblem(" dist/** ", ["dist/**"])).toBe("dist/** is already ignored.");
    expect(globProblem("*.lock", ["dist/**"])).toBeNull();
    expect(globProblem("  ", [])).toBeNull();
  });

  it("warns on the glob syntax the matcher reads literally", () => {
    expect(literalGlobWarning("[abc].pem")).toContain("character class");
    expect(literalGlobWarning("pages/[id].tsx")).toContain("brackets as typed");
    expect(literalGlobWarning("*.{js,ts}")).toContain("not expanded");
    expect(literalGlobWarning(" !keep.lock")).toContain("does not negate");
    expect(literalGlobWarning("a\\*.rs")).toContain("not an escape");
    for (const glob of ["*.lock", "dist/**", "**/*.pem", "src/?.rs", "package-lock.json", "  "]) {
      expect(literalGlobWarning(glob)).toBeNull();
    }
    for (const suggestion of IGNORE_SUGGESTIONS) expect(literalGlobWarning(suggestion.glob)).toBeNull();
  });

  it("offers only suggestions not already present", () => {
    expect(ignoreSuggestions([])).toEqual([...IGNORE_SUGGESTIONS]);
    const left = ignoreSuggestions(["*.lock", "dist/**"]).map((s) => s.glob);
    expect(left).not.toContain("*.lock");
    expect(left).not.toContain("dist/**");
    expect(left).toContain("*.snap");
    expect(ignoreSuggestions(IGNORE_SUGGESTIONS.map((s) => s.glob))).toEqual([]);
  });
});

describe("sizeLimitCommit", () => {
  it("treats empty and zero as no limit", () => {
    expect(sizeLimitCommit("", 500)).toEqual({ kind: "set", kb: 0 });
    expect(sizeLimitCommit("0", 500)).toEqual({ kind: "set", kb: 0 });
    expect(sizeLimitCommit("", 0)).toEqual({ kind: "unchanged", kb: 0 });
  });

  it("sets a new whole number, with or without the unit", () => {
    expect(sizeLimitCommit(" 750 ", 500)).toEqual({ kind: "set", kb: 750 });
    expect(sizeLimitCommit("750 KB", 500)).toEqual({ kind: "set", kb: 750 });
  });

  it("sends nothing when the value is unchanged", () => {
    expect(sizeLimitCommit("500", 500)).toEqual({ kind: "unchanged", kb: 500 });
  });

  it("refuses text that is not a whole number", () => {
    expect(sizeLimitCommit("12.5", 0).kind).toBe("invalid");
    expect(sizeLimitCommit("-3", 0).kind).toBe("invalid");
    expect(sizeLimitCommit("lots", 0).kind).toBe("invalid");
    expect(sizeLimitCommit("99999999999", 0).kind).toBe("invalid");
  });
});

describe("saveTracker", () => {
  const later = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  it("shows Saved, then clears", async () => {
    const states: SaveState[] = [];
    const tracker = saveTracker((s) => states.push(s), 5);
    expect(await tracker.run(async () => {})).toBe(true);
    await later(15);
    expect(states).toEqual(["saving", "saved", "idle"]);
  });

  it("shows Not saved when the patch rejects", async () => {
    const states: SaveState[] = [];
    const tracker = saveTracker((s) => states.push(s), 5);
    expect(
      await tracker.run(async () => {
        throw new Error("refused");
      }),
    ).toBe(false);
    await later(15);
    expect(states).toEqual(["saving", "failed"]);
  });

  it("ignores a stale completion once a newer save has started", async () => {
    const states: SaveState[] = [];
    const tracker = saveTracker((s) => states.push(s), 5);
    let finishFirst = () => {};
    const first = tracker.run(() => new Promise<void>((resolve) => (finishFirst = resolve)));
    const second = tracker.run(async () => {
      throw new Error("refused");
    });
    expect(await second).toBe(false);
    finishFirst();
    await first;
    await later(15);
    expect(states).toEqual(["saving", "saving", "failed"]);
  });
});

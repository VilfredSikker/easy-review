import type { ProjectView } from "$lib/pageTypes";

export function pickedProject(projects: ProjectView[], picked: string | null): ProjectView | null {
  return projects.find((p) => p.id === picked) ?? projects.find((p) => p.is_active) ?? projects[0] ?? null;
}

export function stepProject(projects: ProjectView[], currentId: string, key: string): string | null {
  if (projects.length === 0) return null;
  const index = projects.findIndex((p) => p.id === currentId);
  const last = projects.length - 1;
  const targets: Record<string, number> = {
    ArrowDown: Math.min(index + 1, last),
    ArrowUp: Math.max(index - 1, 0),
    Home: 0,
    End: last,
  };
  if (!(key in targets)) return null;
  return projects[targets[key]]?.id ?? null;
}

export function displayRemote(remote: string): string {
  const trimmed = remote.trim().replace(/\.git$/i, "").replace(/\/+$/, "");
  const github = /github\.com[:/]+([^/]+\/[^/]+)$/i.exec(trimmed);
  return github ? github[1] : trimmed;
}

export function displayPath(path: string): string {
  return path.replace(/^(\/Users|\/home)\/[^/]+(?=\/|$)/, "~").replace(/^[A-Za-z]:\\Users\\[^\\]+(?=\\|$)/, "~");
}

export interface ProjectLocation {
  short: string;
  full: string;
  remoteOnly: boolean;
}

export function projectLocation(project: ProjectView): ProjectLocation {
  if (project.root_path) return { short: displayPath(project.root_path), full: project.root_path, remoteOnly: false };
  if (project.remote) return { short: displayRemote(project.remote), full: project.remote, remoteOnly: true };
  return { short: "", full: "", remoteOnly: false };
}

export interface ProjectFacts {
  limit: string | null;
  ignored: string | null;
}

export function projectFacts(project: ProjectView): ProjectFacts {
  const kb = project.auto_triage_max_diff_kb ?? 0;
  const ignored = project.review_ignore_globs?.length ?? 0;
  return {
    limit: project.remote && kb > 0 ? `${kb} KB` : null,
    ignored: ignored > 0 ? `${ignored} ignored` : null,
  };
}

export function projectOptionLabel(project: ProjectView): string {
  const { limit, ignored } = projectFacts(project);
  const facts = [limit, ignored].filter((f): f is string => f !== null);
  return facts.length > 0 ? `${project.name} (${facts.join(", ")})` : project.name;
}

export function globProblem(glob: string, existing: readonly string[]): string | null {
  const trimmed = glob.trim();
  if (!trimmed) return null;
  if (existing.includes(trimmed)) return `${trimmed} is already ignored.`;
  return null;
}

const LITERAL_GLOB_SYNTAX: readonly { test: (glob: string) => boolean; reads: string }[] = [
  { test: (g) => /[[\]]/.test(g), reads: "[...] is not a character class here: it matches the brackets as typed." },
  { test: (g) => /[{}]/.test(g), reads: "{a,b} is not expanded: add one pattern for each name." },
  { test: (g) => g.startsWith("!"), reads: "A leading ! does not negate: it matches a name that starts with !." },
  { test: (g) => g.includes("\\"), reads: "\\ is not an escape: it matches a backslash." },
];

export function literalGlobWarning(glob: string): string | null {
  const trimmed = glob.trim();
  return LITERAL_GLOB_SYNTAX.find((rule) => rule.test(trimmed))?.reads ?? null;
}

export interface IgnoreSuggestion {
  glob: string;
  hint: string;
}

export const IGNORE_SUGGESTIONS: readonly IgnoreSuggestion[] = [
  { glob: "*.lock", hint: "Lockfiles named *.lock: yarn.lock, Cargo.lock, bun.lock, Gemfile.lock, poetry.lock" },
  { glob: "package-lock.json", hint: "npm lockfile, in any folder" },
  { glob: "pnpm-lock.yaml", hint: "pnpm lockfile, in any folder" },
  { glob: "dist/**", hint: "Build output under the top-level dist folder" },
  { glob: "*.snap", hint: "Test snapshots" },
  { glob: "*.min.js", hint: "Minified bundles" },
];

export function ignoreSuggestions(existing: readonly string[]): IgnoreSuggestion[] {
  return IGNORE_SUGGESTIONS.filter((s) => !existing.includes(s.glob));
}

const MAX_KB = 4_294_967_295;

export type SizeLimitCommit =
  | { kind: "unchanged"; kb: number }
  | { kind: "set"; kb: number }
  | { kind: "invalid"; message: string };

export function sizeLimitCommit(text: string, current: number): SizeLimitCommit {
  const trimmed = text.trim().replace(/\s*kb$/i, "");
  if (!/^\d*$/.test(trimmed)) return { kind: "invalid", message: "Use a whole number of KB." };
  const kb = trimmed === "" ? 0 : Number(trimmed);
  if (kb > MAX_KB) return { kind: "invalid", message: "That limit is too large." };
  return kb === current ? { kind: "unchanged", kb } : { kind: "set", kb };
}

export type SaveState = "idle" | "saving" | "saved" | "failed";

export interface SaveTracker {
  run: (write: () => Promise<void>) => Promise<boolean>;
  dispose: () => void;
}

export function saveTracker(set: (state: SaveState) => void, clearAfterMs = 1800): SaveTracker {
  let latest = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  return {
    async run(write) {
      const mine = ++latest;
      clearTimeout(timer);
      set("saving");
      try {
        await write();
      } catch {
        if (mine === latest) set("failed");
        return false;
      }
      if (mine !== latest) return true;
      set("saved");
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (mine === latest) set("idle");
      }, clearAfterMs);
      return true;
    },
    dispose() {
      latest += 1;
      clearTimeout(timer);
    },
  };
}

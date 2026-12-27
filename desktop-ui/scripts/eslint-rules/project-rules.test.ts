import { describe, expect, it } from "bun:test";
import { ESLint } from "eslint";

const eslint = new ESLint({ cwd: new URL("../..", import.meta.url).pathname });

async function restricted(code: string, filePath = "src/lib/probe.ts"): Promise<string[]> {
  const [result] = await eslint.lintText(code, { filePath });
  return result.messages.filter((m) => m.ruleId === "no-restricted-syntax").map((m) => m.message);
}

describe("hard-coded hex classes", () => {
  it("flags hex in a string, a template and a Svelte class attribute", async () => {
    /* eslint-disable no-restricted-syntax -- these strings are the hex fixtures the rule is tested on */
    expect(await restricted(`export const c = "px-2 bg-[#1e1e1e]";`)).toHaveLength(1);
    // eslint-disable-next-line no-template-curly-in-string -- source code under test
    expect(await restricted("export const c = (x: string) => `hover:text-[#fff] ${x}`;")).toHaveLength(1);
    const svelte = `<div class="p-1 border-[#abcdef]"></div>\n`;
    /* eslint-enable no-restricted-syntax */
    expect(await restricted(svelte, "src/lib/components/Probe.svelte")).toHaveLength(1);
  });

  it("allows theme tokens and arbitrary values that are not hex", async () => {
    expect(await restricted(`export const c = "bg-[var(--arena-orange)] text-[12px] bg-ink-650";`)).toEqual([]);
    expect(await restricted(`export const c = "#1e1e1e";`)).toEqual([]);
  });
});

describe("snake_case Tauri command args", () => {
  it("flags a snake_case key passed to app.cmd or invoke", async () => {
    expect(await restricted(`app.cmd("generate_diagram", { kind, custom_prompt: null });`)).toHaveLength(1);
    expect(await restricted(`invoke("get_log", { task_id: 1 });`)).toHaveLength(1);
  });

  it("allows camelCase keys and snake_case command names", async () => {
    expect(await restricted(`app.cmd("generate_diagram", { kind, customPrompt: null });`)).toEqual([]);
    expect(await restricted(`invoke("list_available_branches");`)).toEqual([]);
    expect(await restricted(`other("x", { snake_key: 1 });`)).toEqual([]);
  });
});

async function rules(code: string, filePath: string): Promise<string[]> {
  const [result] = await eslint.lintText(code, { filePath });
  return result.messages.map((m) => m.ruleId ?? m.message);
}

const imports = (from: string, name = "x") => `import { ${name} } from "${from}";\nexport const y = ${name};\n`;
const script = (body: string, attributes = "") => `<script lang="ts"${attributes}>\n${body}\n</script>\n`;

describe("SvelteKit imports", () => {
  it("bans every $app import from src/lib", async () => {
    for (const from of ["$app/state", "$app/navigation", "$app/paths"]) {
      expect(await rules(imports(from), "src/lib/probe.ts")).toContain("no-restricted-imports");
    }
  });

  it("lets route files read the page and paths", async () => {
    for (const from of ["$app/state", "$app/paths"]) {
      expect(await rules(script(imports(from)), "src/routes/welcome/+page.svelte")).not.toContain("no-restricted-imports");
    }
  });

  it("allows $app/navigation in the root layout only", async () => {
    const code = script(imports("$app/navigation", "afterNavigate"));
    expect(await rules(code, "src/routes/+layout.svelte")).not.toContain("no-restricted-imports");
    expect(await rules(code, "src/routes/welcome/+page.svelte")).toContain("no-restricted-imports");
    expect(await rules(code, "src/lib/components/EmptyState.svelte")).toContain("no-restricted-imports");
  });

  it("bans the load functions, the root layout included", async () => {
    for (const name of ["invalidate", "invalidateAll", "refreshAll", "preloadData"]) {
      const code = script(imports("$app/navigation", name));
      expect(await rules(code, "src/routes/+layout.svelte")).toContain("no-restricted-imports");
    }
  });

  it("flags a direct goto or preloadCode call and invalidateAll, but not an injected one", async () => {
    for (const code of [`goto("/");`, `preloadCode("/");`, `deps.go({ invalidateAll: true });`]) {
      expect(await restricted(code, "src/lib/nav/probe.ts")).toHaveLength(1);
    }
    expect(await restricted(`deps.goto("/");`, "src/lib/nav/probe.ts")).toEqual([]);
    expect(await restricted(`goto("/");`, "src/routes/probe.ts")).toHaveLength(1);
  });
});

describe("links built by the Navigator", () => {
  it("are allowed in src/lib and flagged in a route file", async () => {
    const code = `${script(`const { nav }: { nav: { href: () => string } } = $props();`)}<a href={nav.href()}>x</a>\n`;
    const rule = "svelte/no-navigation-without-resolve";
    expect(await rules(code, "src/lib/components/Probe.svelte")).not.toContain(rule);
    expect(await rules(code, "src/routes/welcome/+page.svelte")).toContain(rule);
  });
});

describe("er/no-effect", () => {
  const code = script("$effect(() => {});\n$effect.pre(() => {});");

  it("flags effects in the scoped folders", async () => {
    for (const file of ["src/routes/welcome/+page.svelte", "src/lib/components/repoHome/Probe.svelte"]) {
      expect((await rules(code, file)).filter((r) => r === "er/no-effect")).toHaveLength(2);
    }
    expect(await rules(`$effect.root(() => {});`, "src/lib/nav/probe.svelte.ts")).toContain("er/no-effect");
  });

  it("leaves components outside the scope alone", async () => {
    expect(await rules(code, "src/lib/components/Probe.svelte")).not.toContain("er/no-effect");
  });
});

describe("er/no-module-state", () => {
  const flags = async (code: string, file = "src/lib/nav/probe.svelte.ts") =>
    (await rules(code, file)).includes("er/no-module-state");

  it("flags module state, a module effect root and exported instances", async () => {
    expect(await flags(`let a = $state(0);\nexport const read = () => a;`)).toBe(true);
    expect(await flags(`$effect.root(() => {});`)).toBe(true);
    expect(await flags(`export const a = new Map<string, string>();`)).toBe(true);
    expect(await flags(`const a = new Map<string, string>();\nexport { a };`)).toBe(true);
    expect(await flags(`export default new Map<string, string>();`)).toBe(true);
    expect(await flags(script("export const a = new Map();", " module"), "src/routes/Probe.svelte")).toBe(true);
  });

  it("allows state inside a class, a function or a component instance", async () => {
    expect(await flags(`export class A { n = $state(0); }`)).toBe(false);
    expect(await flags(`export function make() { let n = $state(0); return () => n; }`)).toBe(false);
    expect(await flags(`export function make() { return new Map<string, string>(); }`)).toBe(false);
    expect(await flags(`const local = new Set<string>();\nexport const has = (a: string) => local.has(a);`)).toBe(false);
    expect(await flags(script("let n = $state(0);\nn += 1;"), "src/routes/welcome/+page.svelte")).toBe(false);
  });
});

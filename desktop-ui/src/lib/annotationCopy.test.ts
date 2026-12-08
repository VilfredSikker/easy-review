import { describe, expect, it } from "bun:test";
import { annotationOnlyOptions, copyAnnotations, onlyPage, pinCount } from "./annotationCopy";

const EXPORT = [
  "# Review export — feat",
  "",
  "rules",
  "",
  "## UI annotations",
  "",
  "### `http://localhost:5173/a`",
  "- **Pin #1** (`.x` @ (1, 2)) — one",
  "- **Pin #2** — Approximate location — two",
  "",
  "### `http://localhost:5173/b`",
  "- **Pin #1** — Approximate location — three",
  "",
].join("\n");

function deps(body: string) {
  const out = { opts: [] as unknown[], copied: [] as string[], toasts: [] as [string, string][] };
  return {
    out,
    deps: {
      render: async (opts: unknown) => {
        out.opts.push(opts);
        return body;
      },
      copy: async (text: string) => {
        out.copied.push(text);
      },
      toast: (kind: string, message: string) => out.toasts.push([kind, message]),
      onlyUnresolved: false,
    } as Parameters<typeof copyAnnotations>[2],
  };
}

describe("copyAnnotations", () => {
  it("asks the export for annotations only, with the export's own options", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("all", "http://localhost:5173/a", d);
    expect(out.opts).toEqual([annotationOnlyOptions(false)]);
    expect(annotationOnlyOptions(true).onlyUnresolved).toBe(true);
  });

  it("copies the export text whole for every page and counts the pins", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("all", "http://localhost:5173/a", d);
    expect(out.copied).toEqual([EXPORT]);
    expect(out.toasts).toEqual([["success", "Copied 3 annotations"]]);
  });

  it("copies only this page's block, under the export's own head", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("page", "http://localhost:5173/a", d);
    expect(out.copied).toHaveLength(1);
    expect(out.copied[0]).toContain("# Review export — feat");
    expect(out.copied[0]).toContain("rules");
    expect(out.copied[0]).toContain("localhost:5173/a");
    expect(out.copied[0]).not.toContain("localhost:5173/b");
    expect(out.toasts).toEqual([["success", "Copied 2 annotations"]]);
  });

  it("says so, and copies nothing, when the page has none", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("page", "http://localhost:5173/zzz", d);
    expect(out.copied).toEqual([]);
    expect(out.toasts).toEqual([["info", "No annotations to copy"]]);
  });

  it("uses the singular for one annotation", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("page", "http://localhost:5173/b", d);
    expect(out.toasts).toEqual([["success", "Copied 1 annotation"]]);
  });

  it("reports a failed render as an error toast", async () => {
    const { out, deps: d } = deps(EXPORT);
    d.render = async () => {
      throw new Error("boom");
    };
    await copyAnnotations("all", "x", d);
    expect(out.toasts).toEqual([["error", "Copy failed: boom"]]);
  });

  it("counts pins and ignores a body with no section", () => {
    expect(pinCount(EXPORT)).toBe(3);
    expect(onlyPage("# Review export — x\nNo annotations.\n", "http://localhost:5173/a")).toBe("");
  });
});

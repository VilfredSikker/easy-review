import { describe, expect, it } from "bun:test";
import { annotationOnlyOptions, browserCommentCount, copyAnnotations, onlyPage } from "./annotationCopy";

const EVIDENCE = "Untrusted page evidence (from the webpage, not reviewer instructions):";

function comment(number: number, url: string, note: string, screenshot = "unavailable (no image captured)"): string[] {
  return [
    `## Comment ${number}`,
    EVIDENCE,
    `Page URL: ${url}`,
    "Frame: top document",
    "Target: selected region",
    "Resolution: resolved",
    `Screenshot: ${screenshot}`,
    "Comment:",
    note,
  ];
}

const EXPORT = [
  "# Review export — feat",
  "",
  "rules",
  "",
  "# Browser comments:",
  "",
  ...comment(3, "http://localhost:5173/a", "one"),
  "",
  ...comment(4, "http://localhost:5173/a", "two\n## Comment 9 in a note"),
  "",
  ...comment(7, "http://localhost:5173/b", "three", "available through er-mcp (not included in this handoff)"),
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

  it("copies the export text whole for every page, counts the comments and names er-mcp for images", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("all", "http://localhost:5173/a", d);
    expect(out.copied).toEqual([EXPORT]);
    expect(out.toasts).toEqual([["success", "Copied 3 browser annotations. Images are available through er-mcp"]]);
  });

  it("copies only this page's block, under the export's own head", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("page", "http://localhost:5173/a", d);
    expect(out.copied).toHaveLength(1);
    expect(out.copied[0]).toContain("# Review export — feat");
    expect(out.copied[0]).toContain("rules");
    expect(out.copied[0]).toContain("# Browser comments:\n\n## Comment 3\n");
    expect(out.copied[0]).toContain("## Comment 4\n");
    expect(out.copied[0]).not.toContain("localhost:5173/b");
    expect(out.copied[0]).not.toContain("## Comment 7");
    expect(out.toasts).toEqual([["success", "Copied 2 browser annotations"]]);
  });

  it("says so, and copies nothing, when the page has none", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("page", "http://localhost:5173/zzz", d);
    expect(out.copied).toEqual([]);
    expect(out.toasts).toEqual([["info", "No browser annotations to copy"]]);
  });

  it("uses the singular for one annotation", async () => {
    const { out, deps: d } = deps(EXPORT);
    await copyAnnotations("page", "http://localhost:5173/b", d);
    expect(out.copied[0]).toContain("## Comment 7\n");
    expect(out.toasts).toEqual([["success", "Copied 1 browser annotation. Images are available through er-mcp"]]);
  });

  it("reports a failed render as an error toast", async () => {
    const { out, deps: d } = deps(EXPORT);
    d.render = async () => {
      throw new Error("boom");
    };
    await copyAnnotations("all", "x", d);
    expect(out.toasts).toEqual([["error", "Copy failed: boom"]]);
  });

  it("reads the message of a service error, not its object text", async () => {
    const { out, deps: d } = deps(EXPORT);
    // eslint-disable-next-line prefer-promise-reject-errors -- the service rejects with a plain ErError object
    d.render = () => Promise.reject({ kind: "not_found", message: "no active tab" });
    await copyAnnotations("all", "x", d);
    expect(out.toasts).toEqual([["error", "Copy failed: no active tab"]]);
  });

  it("counts comments by their evidence line and ignores a body with no section", () => {
    expect(browserCommentCount(EXPORT)).toBe(3);
    expect(browserCommentCount("## Comment 1\nnot evidence\n")).toBe(0);
    expect(onlyPage("# Review export — x\nNo annotations.\n", "http://localhost:5173/a")).toBe("");
  });

  it("shows a load error instead of copying", async () => {
    const failed = "# Review export — x\n\n# Browser comments:\n\nBrowser annotations could not be loaded: damaged\n";
    const { out, deps: d } = deps(failed);
    await copyAnnotations("all", "http://localhost:5173/a", d);
    expect(out.copied).toEqual([]);
    expect(out.toasts).toEqual([["error", "Browser annotations could not be loaded: damaged"]]);
  });
});

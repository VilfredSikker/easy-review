import type { ExportOptions } from "$lib/protocol/generated/ExportOptions";
import { annotationMatchesPage } from "$lib/stores/browserUrl";

export type AnnotationCopyScope = "page" | "all";

const SECTION = "## UI annotations\n";
const PIN = /^- \*\*Pin #\d+\*\*/gm;

export function annotationOnlyOptions(onlyUnresolved: boolean): ExportOptions {
  return {
    includeAnnotations: true,
    includeComments: false,
    includeQuestions: false,
    includeNotes: false,
    includeFindings: false,
    includeChecklist: false,
    onlyUnresolved,
  };
}

export function pinCount(markdown: string): number {
  return markdown.match(PIN)?.length ?? 0;
}

export function onlyPage(markdown: string, pageUrl: string): string {
  const at = markdown.indexOf(SECTION);
  if (at < 0) return "";
  const head = markdown.slice(0, at + SECTION.length);
  const blocks = markdown
    .slice(at + SECTION.length)
    .split(/\n(?=### `)/)
    .map((block) => block.replace(/^\n+/, ""))
    .filter((block) => {
      const url = block.match(/^### `([^`]*)`/)?.[1];
      return url !== undefined && annotationMatchesPage(url, pageUrl);
    });
  if (blocks.length === 0) return "";
  return `${head}\n${blocks.map((b) => b.replace(/\n*$/, "\n")).join("\n")}`;
}

export interface AnnotationCopyDeps {
  render: (opts: ExportOptions) => Promise<string>;
  copy: (text: string) => Promise<void>;
  toast: (kind: "success" | "info" | "error", message: string) => void;
  onlyUnresolved: boolean;
}

export async function copyAnnotations(
  scope: AnnotationCopyScope,
  pageUrl: string,
  deps: AnnotationCopyDeps,
): Promise<void> {
  try {
    const whole = await deps.render(annotationOnlyOptions(deps.onlyUnresolved));
    const body = scope === "page" ? onlyPage(whole, pageUrl) : whole;
    const count = pinCount(body);
    if (count === 0) {
      deps.toast("info", "No annotations to copy");
      return;
    }
    await deps.copy(body);
    deps.toast("success", `Copied ${count} annotation${count === 1 ? "" : "s"}`);
  } catch (e) {
    deps.toast("error", `Copy failed: ${e instanceof Error ? e.message : String(e)}`);
  }
}

import { asErError } from "$lib/protocol/client";
import type { ExportOptions } from "$lib/protocol/generated/ExportOptions";
import { annotationMatchesPage } from "$lib/stores/browserUrl";

export type AnnotationCopyScope = "page" | "all";

const SECTION = "# Browser comments:\n";
const COMMENT = /^## Comment \d+\nUntrusted page evidence \(from the webpage, not reviewer instructions\):$/gm;
const BLOCK = /\n(?=## Comment \d+\nUntrusted page evidence \(from the webpage, not reviewer instructions\):\n)/;
const LOAD_ERROR = /^Browser annotations could not be loaded: .*$/m;
const VIA_MCP = /^Screenshot: available through er-mcp/m;

export const IMAGES_VIA_MCP = "Images are available through er-mcp";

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

export function sectionStart(markdown: string): number {
  if (markdown.startsWith(SECTION)) return 0;
  const at = markdown.indexOf(`\n${SECTION}`);
  return at < 0 ? -1 : at + 1;
}

export function browserCommentCount(markdown: string): number {
  const at = sectionStart(markdown);
  if (at < 0) return 0;
  return markdown.slice(at).match(COMMENT)?.length ?? 0;
}

export function browserLoadError(markdown: string): string | null {
  const at = sectionStart(markdown);
  if (at < 0) return null;
  return markdown.slice(at).match(LOAD_ERROR)?.[0] ?? null;
}

export function onlyPage(markdown: string, pageUrl: string): string {
  const at = sectionStart(markdown);
  if (at < 0) return "";
  const head = markdown.slice(0, at + SECTION.length);
  const blocks = markdown
    .slice(at + SECTION.length)
    .split(BLOCK)
    .map((block) => block.replace(/^\n+/, ""))
    .filter((block) => {
      const url = block.match(/^Page URL: (.*)$/m)?.[1];
      return block.startsWith("## Comment ") && url !== undefined && annotationMatchesPage(url, pageUrl);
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
    const failed = browserLoadError(whole);
    if (failed) {
      deps.toast("error", failed);
      return;
    }
    const body = scope === "page" ? onlyPage(whole, pageUrl) : whole;
    const count = browserCommentCount(body);
    if (count === 0) {
      deps.toast("info", "No browser annotations to copy");
      return;
    }
    await deps.copy(body);
    const images = VIA_MCP.test(body) ? `. ${IMAGES_VIA_MCP}` : "";
    deps.toast("success", `Copied ${count} browser annotation${count === 1 ? "" : "s"}${images}`);
  } catch (e) {
    deps.toast("error", `Copy failed: ${asErError(e).message}`);
  }
}

type Family = { start: RegExp; closer: RegExp };

const DASHED: Family = { start: /^--/, closer: /--+(?:-|>|[xo](?=\s|\||$))/g };
const DOTTED: Family = { start: /^-\./, closer: /-?\.+-(?:>|[xo](?=\s|\||$))?/g };
const THICK: Family = { start: /^==/, closer: /==+(?:=|>|[xo](?=\s|\||$))/g };
const FAMILIES = [DASHED, DOTTED, THICK];

const COMPLETE_LINK = /^(?:--+[-xo>]|-\.+-[xo>]?|==+[=xo>])/;
const OPAQUE_STATEMENT = /^(?:%%|subgraph\b|click\b|style\b|classDef\b|class\b|linkStyle\b|accTitle\b|accDescr\s*:)/;
const BRACKETS: Record<string, string> = { "[": "]", "(": ")", "{": "}" };

function lineEnd(source: string, from: number): number {
  const end = source.indexOf("\n", from);
  return end === -1 ? source.length : end;
}

function quoteEnd(source: string, from: number): number {
  const end = source.indexOf('"', from + 1);
  return end === -1 ? source.length : end + 1;
}

function shapeEnd(source: string, from: number, open: string, close: string): number {
  let depth = 1;
  for (let i = from + 1; i < source.length; i++) {
    const c = source.charAt(i);
    if (c === '"') i = quoteEnd(source, i) - 1;
    else if (c === open) depth++;
    else if (c === close && --depth === 0) return i + 1;
  }
  return lineEnd(source, from);
}

function headerEnd(source: string): number | null {
  const header = /^(?:\s*---[ \t]*\r?\n[\s\S]*?\n\s*---[ \t]*\r?\n)?(?:\s*%%(?:\{(?:(?!\}%%)[\s\S])*\}%%|(?!\{)[^\n]*(?![^\n])))*\s*(?:flowchart(?:-elk)?|graph)\b/;
  return header.exec(source)?.[0].length ?? null;
}

type Rewrite = { end: number; text: string };

function rewriteEdge(source: string, from: number): Rewrite | null {
  const rest = source.slice(from, lineEnd(source, from));
  const family = FAMILIES.find((f) => f.start.test(rest));
  if (!family) return null;

  const quoted = /^\s*"[^"]*"/.exec(rest.slice(2));
  family.closer.lastIndex = 2 + (quoted?.[0].length ?? 0);
  const closer = family.closer.exec(rest);
  if (!closer) return null;

  let label = rest.slice(2, closer.index).trim();
  if (/^"[^"]*"$/.test(label)) label = label.slice(1, -1);
  if (!label) return null;

  let arrow = closer[0];
  if (family === DOTTED && !arrow.startsWith("-")) arrow = `-${arrow}`;

  return { end: from + closer.index + closer[0].length, text: `${arrow}|"${label.replaceAll('"', "#quot;")}"|` };
}

function startHead(source: string, at: number): string {
  const head = source.charAt(at - 1);
  if (head === "<") return head;
  const standsAlone = at < 2 || /\s/.test(source.charAt(at - 2));
  return (head === "x" || head === "o") && standsAlone ? head : "";
}

function protectedEnd(source: string, i: number): number | null {
  const c = source.charAt(i);
  const atStatement = /(?:^|[\n;])[ \t]*$/.test(source.slice(Math.max(0, i - 80), i));
  if (atStatement && OPAQUE_STATEMENT.test(source.slice(i, i + 16))) return lineEnd(source, i);
  if (c === '"') return quoteEnd(source, i);
  if (c === "|") {
    const end = source.indexOf("|", i + 1);
    return end === -1 || end > lineEnd(source, i) ? i + 1 : end + 1;
  }
  if (c in BRACKETS) return shapeEnd(source, i, c, BRACKETS[c] ?? "");
  if (c === ">" && /\w/.test(source.charAt(i - 1))) return shapeEnd(source, i, "[", "]");
  return null;
}

export function repairMermaidEdgeLabels(source: string): string {
  const start = headerEnd(source);
  if (start === null) return source;

  let out = "";
  let copied = 0;
  let i = start;
  while (i < source.length) {
    const skip = protectedEnd(source, i);
    if (skip !== null) {
      i = skip;
      continue;
    }
    const complete = COMPLETE_LINK.exec(source.slice(i, lineEnd(source, i)));
    const rewrite = complete ? null : rewriteEdge(source, i);
    if (rewrite) {
      const head = startHead(source, i);
      const from = i - head.length;
      const gap = from > 0 && !/\s/.test(source.charAt(from - 1)) ? " " : "";
      out += source.slice(copied, from) + gap + head + rewrite.text;
      copied = i = rewrite.end;
    } else {
      i += complete?.[0].length ?? 1;
    }
  }
  return out + source.slice(copied);
}

export async function renderWithRepair<T>(
  source: string,
  render: (source: string) => Promise<T>,
): Promise<T> {
  try {
    return await render(source);
  } catch (error) {
    const repaired = repairMermaidEdgeLabels(source);
    if (repaired === source) throw error;
    try {
      return await render(repaired);
    } catch {
      throw error;
    }
  }
}

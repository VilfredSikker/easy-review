import { describe, expect, it } from "bun:test";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const srcDir = join(here, "../..");
const read = (path: string) => readFileSync(join(srcDir, path), "utf8");
const ADAPTER = join("lib", "stores", "inboxAdapter.ts");

const sources = () =>
  readdirSync(srcDir, { recursive: true, encoding: "utf8" }).filter(
    (f) =>
      /\.(ts|svelte)$/.test(f) &&
      !/\.test\.ts$/.test(f) &&
      !f.includes("protocol/generated/") &&
      !f.startsWith(join("lib", "stories")),
  );
const stripped = (f: string) =>
  read(f)
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/\/\/[^\n]*/g, "");

const READ_FIELD = /\b(read_at_ms|readAtMs)\b/;
const ZERO_TEST = String.raw`(?!\s*(===|!==|==|!=|>)\s*0\b)`;

const wordIn = (names: Set<string>, text: string) => [...names].some((n) => new RegExp(`\\b${n}\\b`).test(text));

function initializer(text: string, from: number): string {
  let depth = 0;
  for (let i = from; i < text.length; i++) {
    const c = text[i];
    if ("([{".includes(c)) depth++;
    else if (")]}".includes(c)) {
      if (depth === 0) return text.slice(from, i);
      depth--;
    } else if (depth === 0 && (c === ";" || c === ",")) return text.slice(from, i);
  }
  return text.slice(from);
}

function readStateNames(texts: string[]): Set<string> {
  const names = new Set(["read_at_ms", "readAtMs"]);
  const binding = /\b(?:(?:const|let|var)\s+(\w+)\s*(?::[^=;]*)?=(?!=)|(\w+)\s*:(?!:))/g;
  let grew = true;
  while (grew) {
    grew = false;
    for (const text of texts) {
      for (const m of text.matchAll(binding)) {
        const name = m[1] ?? m[2];
        if (!names.has(name) && wordIn(names, initializer(text, m.index + m[0].length))) {
          names.add(name);
          grew = true;
        }
      }
    }
  }
  return names;
}

function countsReadState(text: string, names: Set<string>): string[] {
  const hits: string[] = [];
  for (const name of names) {
    const counted = new RegExp(`\\b${name}\\)*\\s*\\.(length|size)\\b${ZERO_TEST}`);
    if (counted.test(text)) hits.push(name);
  }
  const reduce = /\.reduce\(([^;]*)/g;
  for (const m of text.matchAll(reduce)) if (wordIn(names, m[1])) hits.push("reduce");
  return hits;
}

describe("the unread-count scan", () => {
  const names = (src: string) => readStateNames([src]);
  it("follows a read-state filter through later statements to its count", () => {
    const src = "const unread = items.filter((i) => i.read_at_ms == null);\nconst ids = unread.map((i) => i.id);\nconst n = ids.length;";
    expect(countsReadState(src, names(src))).toEqual(["ids"]);
  });

  it("catches a count kept on an object field and read elsewhere", () => {
    const def = "threads.push({ unread: sorted.filter((i) => i.readAtMs == null) });";
    expect(countsReadState("badge = thread.unread.length;", names(def))).toEqual(["unread"]);
  });

  it("catches a reduce over read state", () => {
    const src = "const n = items.reduce((acc, i) => acc + (i.read_at_ms ? 0 : 1), 0);";
    expect(countsReadState(src, names(src))).toEqual(["reduce"]);
  });

  it("lets an emptiness test through", () => {
    const src = "const unreadIds = items.filter((i) => i.read_at_ms == null);\nif (unreadIds.length === 0) return;\nreturn unreadIds.length > 0;";
    expect(countsReadState(src, names(src))).toEqual([]);
  });
});

describe("inbox source scans", () => {
  const READ_STATE = [
    join("lib", "pageTypes.ts"),
    ADAPTER,
    join("lib", "inboxThreads.ts"),
  ];
  it("no module counts the unread items", () => {
    const readState = READ_FIELD;
    expect(sources().filter((f) => !READ_STATE.includes(f) && readState.test(stripped(f)))).toEqual([]);
    const counting = /\.length\b|\.size\b|\+=|\+\+|\breduce\(/;
    const counted = READ_STATE.flatMap((f) =>
      stripped(f)
        .split(/[;{}]/)
        .filter((statement) => readState.test(statement) && counting.test(statement))
        .map((statement) => `${f}: ${statement.trim()}`),
    );
    expect(counted).toEqual([]);
    const tainted = readStateNames(READ_STATE.map(stripped));
    expect(tainted.has("unreadIds")).toBe(true);
    const spread = sources().flatMap((f) => countsReadState(stripped(f), tainted).map((name) => `${f}: ${name}`));
    expect(spread).toEqual([]);
    const readIds = /\breadThreadItemIds\([^;\n]*?\)\)*\s*\.(length|size)\b/;
    expect(sources().filter((f) => readIds.test(stripped(f)))).toEqual([]);
    const adapter = stripped(ADAPTER);
    const getter = adapter.slice(adapter.indexOf("get unreadCount()"), adapter.indexOf("get lastRefreshMs()"));
    expect(getter).toMatch(/return this\.held\(\)\?\.unreadCount \?\? 0;/);
    expect(adapter).not.toMatch(/\b(read_at_ms|readAtMs)\s*(==|!=)/);
    expect(stripped(join("lib", "commandPaletteMenus.ts"))).toMatch(/\$\{inboxResource\.unreadCount\} unread/);
  });

  it("the page reads the inbox through the adapter, not the snapshot", () => {
    const field = /\.(inbox_items|inbox_unread_count|inbox_last_refresh_ms)\b/;
    expect(sources().filter((f) => field.test(stripped(f)))).toEqual([]);
    for (const reader of ["InboxView.svelte", "InboxPanel.svelte", "LeftSidebar.svelte"]) {
      expect({ reader, reads: stripped(join("lib", "components", reader)).includes("inboxResource.items") }).toEqual({
        reader,
        reads: true,
      });
    }
  });

  it("the inbox commands reach the backend only through the adapter and the tabs route", () => {
    const direct =
      /(cmd|invoke|sendPrefetch)(<[^>]*>)?\(\s*["'](mark_inbox_item_read|mark_inbox_items_read|mark_all_inbox_read|clear_read_inbox_items|clear_inbox_items|refresh_notifications|test_native_notification)["']/;
    expect(sources().filter((f) => f !== ADAPTER && direct.test(stripped(f)))).toEqual([]);
  });

});

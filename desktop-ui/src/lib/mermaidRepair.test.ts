import { describe, expect, it } from "bun:test";
import DOMPurify from "dompurify";
import mermaid from "mermaid";
import { renderWithRepair, repairMermaidEdgeLabels } from "./mermaidRepair";

const chart = (body: string) => `flowchart TD\n  ${body}`;

async function parses(source: string): Promise<boolean> {
  const purifier = DOMPurify as unknown as Record<string, unknown>;
  const original = { addHook: purifier.addHook, sanitize: purifier.sanitize };
  Object.assign(purifier, { addHook: () => {}, sanitize: (s: string) => s });
  try {
    await mermaid.parse(source);
    return true;
  } catch {
    return false;
  } finally {
    Object.assign(purifier, original);
  }
}

describe("repairMermaidEdgeLabels", () => {
  it.each([
    ["a -- text --> b", 'a -->|"text"| b'],
    ["a -. text .-> b", 'a -.->|"text"| b'],
    ["a == text ==> b", 'a ==>|"text"| b'],
    ["a -- text --- b", 'a ---|"text"| b'],
    ["a -. text .- b", 'a -.-|"text"| b'],
    ["a == text === b", 'a ===|"text"| b'],
    ["a--text-->b", 'a -->|"text"|b'],
    ["a x-- t --x b", 'a x--x|"t"| b'],
    ["a <-- t --> b", 'a <-->|"t"| b'],
    ["a -- t ---> b", 'a --->|"t"| b'],
    ["a -. uses vite.base.ts .-> b", 'a -.->|"uses vite.base.ts"| b'],
    ["a -- calls foo() --> b", 'a -->|"calls foo()"| b'],
    ['a -- say "hi" --> b', 'a -->|"say #quot;hi#quot;"| b'],
    ['a -- "a --> b" --> c', 'a -->|"a --> b"| c'],
    ["a -- passes --only --> b", 'a -->|"passes --only"| b'],
    ["a -- x --> b -. y.z .-> c == w ==> d", 'a -->|"x"| b -.->|"y.z"| c ==>|"w"| d'],
    ['a -->|"x -- y --> z"| b -. v.ts .-> c', 'a -->|"x -- y --> z"| b -.->|"v.ts"| c'],
  ])("rewrites %s", async (input, expected) => {
    const repaired = repairMermaidEdgeLabels(chart(input));
    expect(repaired).toBe(chart(expected));
    expect(await parses(repaired)).toBe(true);
  });

  it.each([
    'a -->|"uses -- this --> that"| b',
    "a -->|uses a -- b| c",
    "a --> b --- c -.-> d -.- e ==> f === g --x h --o i",
    'a["x -- y --> z"] --> b',
    "a[x -- y --> z] --> b",
    "a(x -. y .-> z) --> b{p == q ==> r}",
    "a>x -- y --> z] --> b",
    "%% a -- b --> c",
    "subgraph s [a -- b --> c]\n  a --> b\n  end",
    "accDescr {\n a -- b --> c\n }",
    "a -- b",
  ])("leaves %s unchanged", (body) => {
    expect(repairMermaidEdgeLabels(chart(body))).toBe(chart(body));
  });

  it("repairs graph sources behind frontmatter and directives", () => {
    const head = "---\ntitle: a -- b --> c\n---\n%%{init: {}}%%\ngraph LR\n";
    expect(repairMermaidEdgeLabels(`${head}a -- t --> b`)).toBe(`${head}a -->|"t"| b`);
  });

  it("repairs behind CRLF frontmatter", () => {
    const head = "---\r\ntitle: a -- b --> c\r\n---\r\ngraph LR\r\n";
    expect(repairMermaidEdgeLabels(`${head}a -- t --> b`)).toBe(`${head}a -->|"t"| b`);
  });

  it.each([
    ["a long percent banner", `${"%".repeat(80)}\n`],
    ["several markers on one comment line", `${"%% a ".repeat(40)}\n`],
    ["many directives", "%%{init: {}}%%\n".repeat(40)],
  ])("reads the header quickly behind %s", (_, head) => {
    const started = performance.now();
    const other = `${head}sequenceDiagram\n  A->>B: a -- text --> b`;
    expect(repairMermaidEdgeLabels(other)).toBe(other);
    expect(repairMermaidEdgeLabels(`${head}graph LR\na -- t --> b`)).toBe(`${head}graph LR\na -->|"t"| b`);
    expect(performance.now() - started).toBeLessThan(500);
  });

  it("leaves other diagram types unchanged", () => {
    const source = "sequenceDiagram\n  A->>B: a -- text --> b";
    expect(repairMermaidEdgeLabels(source)).toBe(source);
  });

  it("makes the reported line parse", async () => {
    const source = chart("tests -. use vite.base.ts .-> build");
    expect(await parses(source)).toBe(false);
    expect(await parses(repairMermaidEdgeLabels(source))).toBe(true);
  });
});

describe("renderWithRepair", () => {
  const broken = chart("a -. x.y .-> b");

  it("retries once with the repaired source", async () => {
    const seen: string[] = [];
    const result = await renderWithRepair(broken, async (source) => {
      seen.push(source);
      if (source === broken) throw new Error("first");
      return "svg";
    });
    expect(result).toBe("svg");
    expect(seen).toEqual([broken, chart('a -.->|"x.y"| b')]);
  });

  it("throws the original error when the retry fails", async () => {
    let calls = 0;
    const run = renderWithRepair(broken, async () => {
      throw new Error(`call ${++calls}`);
    });
    await expect(run).rejects.toThrow("call 1");
    expect(calls).toBe(2);
  });

  it("does not retry when there is nothing to repair", async () => {
    let calls = 0;
    const run = renderWithRepair(chart("a --> b"), async () => {
      throw new Error(`call ${++calls}`);
    });
    await expect(run).rejects.toThrow("call 1");
    expect(calls).toBe(1);
  });
});

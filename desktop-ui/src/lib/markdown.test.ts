import { describe, expect, it } from "bun:test";
import { parseMarkdown, renderInline, type MarkdownNode } from "./markdown";

function tableOf(nodes: MarkdownNode[]) {
  const t = nodes.find((n) => n.t === "table");
  if (!t || t.t !== "table") throw new Error("no table node");
  return t;
}

describe("parseMarkdown tables", () => {
  it("parses a basic GFM table", () => {
    const md = ["| Term | Meaning |", "| --- | --- |", "| type | A keyword |", "| as const | Seals an array |"].join("\n");
    const t = tableOf(parseMarkdown(md));
    expect(t.header).toEqual(["Term", "Meaning"]);
    expect(t.rows).toEqual([
      ["type", "A keyword"],
      ["as const", "Seals an array"],
    ]);
  });

  it("reads alignment from the delimiter row", () => {
    const md = ["| L | C | R |", "| :--- | :--: | ---: |", "| a | b | c |"].join("\n");
    const t = tableOf(parseMarkdown(md));
    expect(t.align).toEqual(["left", "center", "right"]);
  });

  it("supports tables without outer pipes", () => {
    const md = ["a | b", "--- | ---", "1 | 2"].join("\n");
    const t = tableOf(parseMarkdown(md));
    expect(t.header).toEqual(["a", "b"]);
    expect(t.rows).toEqual([["1", "2"]]);
  });

  it("honors escaped pipes inside cells", () => {
    const md = ["| a | b |", "| --- | --- |", "| x \\| y | z |"].join("\n");
    const t = tableOf(parseMarkdown(md));
    expect(t.rows[0]).toEqual(["x | y", "z"]);
  });

  it("does not treat a pipe line without a delimiter row as a table", () => {
    const md = "this | is not | a table";
    const nodes = parseMarkdown(md);
    expect(nodes.every((n) => n.t !== "table")).toBe(true);
    expect(nodes[0]).toEqual({ t: "p", v: "this | is not | a table" });
  });

  it("does not treat prose above a dashed rule as a table (column count must match)", () => {
    const md = ["a | b", "-----", "c | d"].join("\n");
    const nodes = parseMarkdown(md);
    expect(nodes.every((n) => n.t !== "table")).toBe(true);
  });

  it("ends the table at a blank line and resumes normal parsing", () => {
    const md = ["| a | b |", "| --- | --- |", "| 1 | 2 |", "", "after"].join("\n");
    const nodes = parseMarkdown(md);
    const t = tableOf(nodes);
    expect(t.rows).toEqual([["1", "2"]]);
    expect(nodes[nodes.length - 1]).toEqual({ t: "p", v: "after" });
  });

  it("renders inline markup inside cells", () => {
    expect(renderInline("**bold** and `code`")).toBe("<strong>bold</strong> and <code>code</code>");
  });

  it("escapes quotes so a link URL cannot break out of the href attribute", () => {
    const html = renderInline('[hi](https://e.com"onmouseover="alert(1))');
    expect(html).not.toContain('"onmouseover="');
    expect(html).toContain("&quot;onmouseover=");
  });
});

describe("renderInline bare URLs", () => {
  it("linkifies a bare http(s) URL", () => {
    expect(renderInline("see https://example.com/x for more")).toBe(
      'see <a href="https://example.com/x" rel="noreferrer">https://example.com/x</a> for more',
    );
  });

  it("keeps query strings (escaped &) inside a single href", () => {
    const html = renderInline("https://e.com/p?a=1&b=2");
    expect(html).toBe(
      '<a href="https://e.com/p?a=1&amp;b=2" rel="noreferrer">https://e.com/p?a=1&amp;b=2</a>',
    );
  });

  it("peels trailing sentence punctuation out of the link", () => {
    expect(renderInline("go to https://e.com.")).toBe(
      'go to <a href="https://e.com" rel="noreferrer">https://e.com</a>.',
    );
  });

  it("peels an unbalanced closing paren but keeps balanced ones", () => {
    expect(renderInline("(https://e.com/x)")).toBe(
      '(<a href="https://e.com/x" rel="noreferrer">https://e.com/x</a>)',
    );
    expect(renderInline("https://e.com/foo_(bar)")).toBe(
      '<a href="https://e.com/foo_(bar)" rel="noreferrer">https://e.com/foo_(bar)</a>',
    );
  });

  it("does not double-link a URL already inside a markdown link", () => {
    expect(renderInline("[site](https://e.com)")).toBe(
      '<a href="https://e.com" rel="noreferrer">site</a>',
    );
  });

  it("does not link a URL inside a code span", () => {
    expect(renderInline("`https://e.com`")).toBe("<code>https://e.com</code>");
  });

  it("keeps the ';' that terminates an escaped entity at the end of a URL", () => {
    // A URL ending in '&' escapes to '...&amp;'; peeling the ';' would corrupt it.
    expect(renderInline("https://e.com/x?ref=&")).toBe(
      '<a href="https://e.com/x?ref=&amp;" rel="noreferrer">https://e.com/x?ref=&amp;</a>',
    );
  });

  it("still peels a real trailing semicolon (not part of an entity)", () => {
    expect(renderInline("see https://e.com/x;")).toBe(
      'see <a href="https://e.com/x" rel="noreferrer">https://e.com/x</a>;',
    );
  });
});

function elapsed(run: () => unknown): number {
  const start = performance.now();
  run();
  return performance.now() - start;
}

function elements(html: string): { tag: string; attributes: Record<string, string> }[] {
  const found: { tag: string; attributes: Record<string, string> }[] = [];
  new HTMLRewriter()
    .on("*", {
      element(el) {
        found.push({ tag: el.tagName, attributes: Object.fromEntries(el.attributes) });
      },
    })
    .transform(html);
  return found;
}

describe("renderInline on hostile text", () => {
  const n = 60_000;
  const inline: [string, string][] = [
    ["closing parens after a URL", "https://x" + ")".repeat(n)],
    ["semicolons after a URL", "https://x" + ";".repeat(n)],
    ["punctuation inside a URL", "https://x" + ".".repeat(n) + "x"],
    ["open brackets", "[".repeat(n)],
    ["unfinished links", "[a](http://x".repeat(n / 12)],
    ["asterisks", "**a".repeat(n / 3)],
  ];
  for (const [name, text] of inline) {
    it("stays fast on many " + name, () => {
      expect(elapsed(() => renderInline(text))).toBeLessThan(200);
    });
  }

  it("keeps every trailing paren outside the link", () => {
    expect(renderInline("https://x.y/a_(b))).")).toBe(
      '<a href="https://x.y/a_(b)" rel="noreferrer">https://x.y/a_(b)</a>)).',
    );
  });

  it("gives a link no attribute but href and rel", () => {
    const evil = "https://y/style=position:fixed;inset:0;z-index:99999;opacity:0;color:red";
    for (const text of [
      "[t](http://x/;" + evil + ")",
      "[t](http://x/(" + evil + ")",
      "[t](http://x/*a;" + evil + "*)",
      "[t](http://x/**;" + evil + "**)",
      "[t](http://x/`;" + evil + "`)",
      "[see ;" + evil + "](http://x/)",
      "<0> <1> [t](http://x/;" + evil + ")",
    ]) {
      const drawn = elements(renderInline(text));
      expect(drawn.filter((el) => el.tag === "a").length).toBeGreaterThan(0);
      for (const { tag, attributes } of drawn) {
        expect(Object.keys(attributes)).toEqual(tag === "a" ? ["href", "rel"] : []);
      }
    }
  });

  it("links the whole target of a markdown link", () => {
    expect(renderInline("[t](http://x/;https://y/*a*)")).toBe(
      '<a href="http://x/;https://y/*a*" rel="noreferrer">t</a>',
    );
  });

  it("still formats a link label and text around a link", () => {
    expect(renderInline("**see [the *new* `x`](https://e.com)**")).toBe(
      '<strong>see <a href="https://e.com" rel="noreferrer">the <em>new</em> <code>x</code></a></strong>',
    );
  });
});

describe("parseMarkdown on hostile text", () => {
  it("does not expand a wide header over many short rows into cells", () => {
    const text = ["a|".repeat(8_000), "-|".repeat(8_000), "|\n".repeat(16_000)].join("\n");
    const cells = parseMarkdown(text).reduce(
      (total, node) => total + (node.t === "table" ? node.header.length * (node.rows.length + 1) : 0),
      0,
    );
    expect(cells).toBeLessThanOrEqual(20_000);
  });

  it("stays fast on tables over the limit between headings", () => {
    expect(elapsed(() => parseMarkdown("a|b\n-|-\n# |\n".repeat(5_000)))).toBeLessThan(200);
  });

  it("limits the cells of many tables together", () => {
    const table = ["a|".repeat(140), "-|".repeat(140), "|\n".repeat(139)].join("\n") + "\n";
    const nodes = parseMarkdown(table.repeat(70));
    const cells = nodes.reduce(
      (total, node) => total + (node.t === "table" ? node.header.length * (node.rows.length + 1) : 0),
      0,
    );
    expect(cells).toBeGreaterThan(0);
    expect(cells).toBeLessThanOrEqual(20_000);
  });

  it("stays fast on a heading and a list item of spaces before a line separator", () => {
    const text = " ".repeat(60_000) + "a" + String.fromCharCode(0x2028) + "b";
    expect(elapsed(() => parseMarkdown("# " + text))).toBeLessThan(200);
    expect(elapsed(() => parseMarkdown("- " + text))).toBeLessThan(200);
  });
});

import { plugin } from "bun";
import { describe, expect, it } from "bun:test";
import { compile, preprocess } from "svelte/compiler";
import { render } from "svelte/server";

plugin({
  name: "data-table-svelte",
  setup(build) {
    build.onLoad({ filter: /\.svelte$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const processed = await preprocess(
        source,
        [
          {
            script: ({ content, attributes }) =>
              attributes.lang === "ts"
                ? { code: new Bun.Transpiler({ loader: "ts" }).transformSync(content) }
                : { code: content },
          },
        ],
        { filename: path },
      );
      const { js } = compile(processed.code, { generate: "server", filename: path });
      return { contents: js.code, loader: "js" };
    });
  },
});

const { default: DataTable } = await import("./DataTable.svelte");
const { default: FilterChips } = await import("./FilterChips.svelte");

interface Doc {
  name: string;
  files: number;
}

const columns = [
  { label: "Doc", value: (d: Doc) => d.name },
  { label: "Files", value: (d: Doc) => d.files, numeric: true },
];

const table = (rows: Doc[], empty?: string) =>
  render(DataTable<Doc>, { props: { columns, rows, rowKey: (d) => d.name, empty } }).body;

describe("DataTable", () => {
  it("renders a header per column and a row per item, right-aligning numbers", () => {
    const body = table([{ name: "ledger-store", files: 14 }]);
    expect(body).toMatch(/<th class="[^"]*text-right[^"]*" scope="col">Files<\/th>/);
    expect(body).toContain("ledger-store");
    expect(body).toMatch(/<td class="[^"]*text-right font-mono[^"]*">.*14/s);
  });

  it("shows the empty text across every column", () => {
    expect(table([], "No docs yet")).toMatch(/colspan="2">No docs yet<\/td>/);
    expect(table([])).not.toContain("<td");
  });
});

describe("FilterChips", () => {
  it("labels each chip with its count and presses the chosen one", () => {
    const { body } = render(FilterChips<"waiting" | "kept">, {
      props: {
        options: [
          { value: "waiting", label: "Waiting", count: 5 },
          { value: "kept", label: "Kept" },
        ],
        value: "waiting",
        ariaLabel: "Memory filter",
        onchange: () => {},
      },
    });
    expect(body).toContain('aria-label="Memory filter"');
    expect(body).toMatch(/aria-pressed="true"[^>]*>\s*Waiting 5\s*</);
    expect(body).toMatch(/aria-pressed="false"[^>]*>\s*Kept\s*</);
  });
});

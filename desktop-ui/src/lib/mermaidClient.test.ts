import { describe, expect, it, mock } from "bun:test";

let activeTheme = "";
let pendingRenders: (() => void)[] = [];

mock.module("mermaid", () => ({
  default: {
    initialize(config: { themeVariables: { background: string } }) {
      activeTheme = config.themeVariables.background;
    },
    render(_id: string, source: string) {
      return new Promise<{ svg: string }>((resolve) => {
        pendingRenders.push(() => resolve({ svg: `<svg data-bg="${activeTheme}">${source}</svg>` }));
      });
    },
  },
}));

const { renderMermaid } = await import("./mermaidClient");
const { APP_THEMES } = await import("./themes");

async function settle(): Promise<void> {
  for (let i = 0; i < 20; i++) await Promise.resolve();
}

describe("renderMermaid", () => {
  it("draws each diagram in the theme it was asked for when the theme switches mid-render", async () => {
    const [x, y] = APP_THEMES;
    expect(x.surface).not.toBe(y.surface);
    pendingRenders = [];
    const first = renderMermaid("graph LR; A-->B", x);
    await settle();
    const second = renderMermaid("graph LR; C-->D", y);
    await settle();
    while (pendingRenders.length) {
      pendingRenders.shift()?.();
      await settle();
    }
    expect(await first).toContain(`data-bg="${x.surface}"`);
    expect(await second).toContain(`data-bg="${y.surface}"`);
    pendingRenders = [];
    expect(await renderMermaid("graph LR; A-->B", x)).toContain(`data-bg="${x.surface}"`);
  });
});

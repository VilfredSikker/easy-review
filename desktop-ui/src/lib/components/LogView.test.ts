import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const src = readFileSync(join(here, "LogView.svelte"), "utf8");
const read = (path: string) => readFileSync(join(here, path), "utf8");

describe("LogView", () => {
  it("reads the pushed log(tab) resource and lets a story inject one", () => {
    expect(src).toContain("logResource.log");
    expect(src).toContain("logOverride !== undefined ? logOverride : logResource.log");
    expect(src).not.toMatch(/invoke\(|er_fetch|setInterval/);
  });

  it("writes nothing", () => {
    expect(src).not.toContain("app.cmd(");
  });

  it("lists every entry in the service's order, items and commits", () => {
    expect(src).toContain("{#each entries as entry (entryKey(entry))}");
    expect(src).toContain("{#if isItem(entry)}");
    expect(src).toContain("entry.short_sha");
  });

  it("keeps closed items in the list, dimmed", () => {
    expect(src).toContain("{isClosed(entry.status) ? 'opacity-50' : ''}");
    expect(src).not.toMatch(/entries\.filter|items\.filter/);
  });

  it("shows the selected item's code at the time and its events since", () => {
    expect(src).toContain("selectedItem(items, chosen)");
    expect(src).toContain("{#each selected.code_at_the_time as line, i (i)}");
    expect(src).toContain('line.own ? "text-fg" : "text-fg-3"');
    expect(src).toContain("{NO_SAVED_CODE}");
    expect(src).toContain("{#each selected.events as event, i");
    expect(src).toContain("eventLabel(event)");
  });

  it("colours through theme tokens only", () => {
    expect(src).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(src).not.toMatch(/rgba?\(/);
  });

  it("is a main view the app draws, with the diff's bare keys off while it shows", () => {
    expect(read("../viewMode.ts")).toContain('| "log"');
    const app = read("../../App.svelte");
    expect(app).toContain('{:else if app.mainView === "log"}');
    expect(app).toContain("<LogView />");
    expect(read("../stores/keyboard.ts")).toContain('if (app.mainView === "inbox" || app.mainView === "log") return;');
  });

  it("opens from the palette and the Comments tab", () => {
    expect(read("../commandPaletteMenus.ts")).toContain('app.setMainView("log")');
    expect(read("rpanel/CommentsTab.svelte")).toContain('{ glyph: "≡", label: "Open the Log", run: () => app.setMainView("log") }');
  });
});

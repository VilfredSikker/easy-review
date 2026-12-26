import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const src = readFileSync(join(here, "LogView.svelte"), "utf8");
const read = (path: string) => readFileSync(join(here, path), "utf8");

describe("LogView", () => {
  it("draws the log its page reads from log(tab), and fetches nothing itself", () => {
    expect(src).toContain("const { log, loading = false, onBack }: Props = $props();");
    expect(src).not.toMatch(/invoke\(|er_fetch|setInterval/);
    const page = read("../../routes/pr/[tab]/log/+page.svelte");
    expect(page).toContain("new LogAdapter({ store: getBackend().resources, activeKey: () => tab.key })");
    expect(page).toContain("<LogView log={logs.log} loading={logs.loading} onBack={() => void nav.leave()} />");
  });

  it("writes nothing", () => {
    expect(src).not.toContain("app.cmd(");
  });

  it("lists every entry in the service's order, items and commits", () => {
    expect(src).toContain("{#each entries as entry (entryKey(entry))}");
    expect(src).toContain("{#if isItem(entry)}");
    expect(src).toContain("entry.short_sha");
  });

  it("shows each linked commit on its item and each commit's linked items in the list", () => {
    expect(src).toContain('event.kind === "linked_commit" && commitSubject(log, event.commit)');
    expect(src).toContain("entry.items.slice(0, LINKED_ITEMS_SHOWN)");
    expect(src).toContain("{#each shown as id (id)}");
    expect(src).toContain("{linkedItemLabel(items, id)}");
    expect(src).toContain("aria-pressed={selected?.id === id}");
    expect(src).toContain("onclick={() => choose(id)}");
  });

  it("keeps closed items in the list, dimmed with a muted token", () => {
    expect(src).toContain("{isClosed(entry.status) ? 'text-fg-3' : 'text-fg'}");
    expect(src).not.toContain("opacity-");
    expect(src).not.toMatch(/entries\.filter|items\.filter/);
  });

  it("leaves keys to the overlays, the empty state and the global handler", () => {
    expect(src).toContain("app.showEmptyState ||");
    expect(src).toContain("commandPalette.open ||");
    expect(src).toContain("arena.overlayOpen ||");
    expect(src).toContain("logKeyAction(e, e.target as HTMLElement | null, blocked)");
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

  it("is a tab page, with the diff's bare keys off while it shows", () => {
    expect(read("../viewMode.ts")).toContain('| "log"');
    expect(read("shell/ReviewArea.svelte")).not.toContain("LogView");
    expect(read("../stores/keyboard.ts")).toContain('if (app.mainView === "inbox" || app.mainView === "log") return;');
  });

  it("opens from the palette and the Comments tab", () => {
    expect(read("../commandPaletteMenus.ts")).toContain('app.setMainView("log")');
    expect(read("rpanel/CommentsTab.svelte")).toContain('{ glyph: "≡", label: "Open the Log", run: () => app.setMainView("log") }');
  });
});

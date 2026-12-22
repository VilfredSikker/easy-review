import { describe, expect, it } from "bun:test";
import type { Log, LogItem } from "$lib/types";
import {
  commitSubject,
  entryKey,
  eventLabel,
  isClosed,
  itemHeadline,
  itemLocation,
  linkedItemLabel,
  logItems,
  logKeyAction,
  logStatusCounts,
  selectedItem,
  shortSha,
  statusSummary,
  stepSelection,
} from "./logView";

function item(over: Partial<LogItem>): LogItem {
  return {
    id: "i",
    kind: "note",
    file: "src/a.rs",
    line: 3,
    line_end: null,
    side: "new",
    author: "You",
    at: "2026-12-01T10:00:00Z",
    title: "",
    body_markdown: "a note",
    severity: null,
    status: "open",
    commit: null,
    code_at_the_time: [],
    events: [],
    ...over,
  };
}

const LOG: Log = {
  entries: [
    { entry: "item", ...item({ id: "a", status: "resolved" }) },
    { entry: "commit", sha: "abcdef1234", short_sha: "abcdef1", subject: "Fix it", author: "dev", at: "2026-12-01T11:00:00Z", items: ["b"] },
    { entry: "item", ...item({ id: "b", status: "changed_since" }) },
    { entry: "item", ...item({ id: "c", status: "dismissed", kind: "finding" }) },
  ],
};

describe("the Log view", () => {
  it("keeps closed items in the list, in the order the service sent", () => {
    expect(logItems(LOG).map((i) => i.id)).toEqual(["a", "b", "c"]);
    expect(logItems(null)).toEqual([]);
  });

  it("calls resolved and dismissed closed, and nothing else", () => {
    expect(isClosed("resolved")).toBe(true);
    expect(isClosed("dismissed")).toBe(true);
    expect(isClosed("open")).toBe(false);
    expect(isClosed("changed_since")).toBe(false);
    expect(isClosed("detached")).toBe(false);
  });

  it("keys an item and a commit apart", () => {
    expect(LOG.entries.map(entryKey)).toEqual(["item:a", "commit:abcdef1234", "item:b", "item:c"]);
  });

  it("counts and summarises the statuses in the Log's words", () => {
    const counts = logStatusCounts(logItems(LOG));
    expect(counts).toEqual({ open: 0, changed_since: 1, resolved: 1, dismissed: 1, detached: 0 });
    expect(statusSummary(counts)).toBe("1 changed since · 1 resolved · 1 dismissed");
  });

  it("selects the chosen item, else the first, and steps over commits within bounds", () => {
    const items = logItems(LOG);
    expect(selectedItem(items, "b")?.id).toBe("b");
    expect(selectedItem(items, "gone")?.id).toBe("a");
    expect(selectedItem([], null)).toBeNull();
    expect(stepSelection(items, "a", 1)).toBe("b");
    expect(stepSelection(items, "c", 1)).toBe("c");
    expect(stepSelection(items, "a", -1)).toBe("a");
    expect(stepSelection(items, null, 1)).toBe("b");
    expect(stepSelection([], null, 1)).toBeNull();
  });

  it("formats an item's place, headline and commit", () => {
    expect(itemLocation(item({ line: 3, line_end: 3 }))).toBe("src/a.rs:3");
    expect(itemLocation(item({ line: 3, line_end: 9 }))).toBe("src/a.rs:3–9");
    expect(itemLocation(item({ line: null }))).toBe("src/a.rs");
    expect(itemHeadline(item({ title: "Null deref", body_markdown: "long" }))).toBe("Null deref");
    expect(itemHeadline(item({ body_markdown: "a\n\n b" }))).toBe("a b");
    expect(itemHeadline(item({ body_markdown: "x".repeat(200) })).length).toBe(120);
    expect(shortSha("0123456789")).toBe("0123456");
    expect(shortSha(null)).toBe("");
  });

  it("names each event since, with its disposition", () => {
    const at = "";
    const base = { at, body_markdown: "", id: null, disposition: null, commit: null };
    expect(eventLabel({ ...base, kind: "reply", author: "AI" })).toBe("AI replied");
    expect(eventLabel({ ...base, kind: "reply", author: "" })).toBe("You replied");
    expect(eventLabel({ ...base, kind: "lines_changed", author: "" })).toBe("its lines changed since");
    expect(eventLabel({ ...base, kind: "resolved", author: "", disposition: "fixed" })).toBe("resolved · fixed");
    expect(eventLabel({ ...base, kind: "resolved", author: "" })).toBe("resolved");
    expect(eventLabel({ ...base, kind: "dismissed", author: "", disposition: "does_not_matter" })).toBe(
      "dismissed · does not matter",
    );
    expect(eventLabel({ ...base, kind: "linked_commit", author: "", commit: "abcdef1234" })).toBe("commit abcdef1");
  });

  it("names a linked commit by the subject the Log lists for it, and nothing when it is not listed", () => {
    expect(commitSubject(LOG, "ABCDEF1234")).toBe("Fix it");
    expect(commitSubject(LOG, "0000000000")).toBe("");
    expect(commitSubject(LOG, null)).toBe("");
    expect(commitSubject(null, "abcdef1234")).toBe("");
  });

  it("names each item a commit links by its kind, or by its id when the Log has no such item", () => {
    const items = logItems(LOG);
    expect(linkedItemLabel(items, "b")).toBe("→ Note");
    expect(linkedItemLabel(items, "c")).toBe("→ Finding");
    expect(linkedItemLabel(items, "gone")).toBe("→ gone");
  });
});

describe("the Log's keys", () => {
  const key = (k: string, over: Partial<KeyboardEvent> = {}) => ({
    key: k,
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    defaultPrevented: false,
    ...over,
  });
  const body = { tagName: "BODY", isContentEditable: false };

  it("moves with j/k and the arrows, and leaves with Esc", () => {
    expect(logKeyAction(key("j"), body, false)).toBe("next");
    expect(logKeyAction(key("ArrowDown"), body, false)).toBe("next");
    expect(logKeyAction(key("k"), body, false)).toBe("prev");
    expect(logKeyAction(key("ArrowUp"), body, false)).toBe("prev");
    expect(logKeyAction(key("Escape"), body, false)).toBe("back");
    expect(logKeyAction(key("x"), body, false)).toBeNull();
  });

  it("does not leave on an Esc the global handler already used", () => {
    expect(logKeyAction(key("Escape", { defaultPrevented: true }), body, false)).toBeNull();
    expect(logKeyAction(key("j", { defaultPrevented: true }), body, false)).toBeNull();
  });

  it("does nothing while blocked, with a modifier, or in a field", () => {
    expect(logKeyAction(key("j"), body, true)).toBeNull();
    expect(logKeyAction(key("Escape"), body, true)).toBeNull();
    expect(logKeyAction(key("j", { metaKey: true }), body, false)).toBeNull();
    expect(logKeyAction(key("j", { ctrlKey: true }), body, false)).toBeNull();
    expect(logKeyAction(key("j"), { tagName: "INPUT", isContentEditable: false }, false)).toBeNull();
    expect(logKeyAction(key("j"), { tagName: "DIV", isContentEditable: true }, false)).toBeNull();
    expect(logKeyAction(key("j"), null, false)).toBe("next");
  });
});

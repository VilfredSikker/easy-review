import { plugin } from "bun";
import { describe, expect, it } from "bun:test";
import { compile, compileModule, preprocess } from "svelte/compiler";
import { render } from "svelte/server";
import type { Memory } from "$lib/protocol/generated/Memory";
import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
import { lastUsedLabel, memoryPageView, parseShow, provenanceLine, sourceLabel, usedLabel } from "./memoryPageModel";

plugin({
  name: "memory-page-svelte",
  setup(build) {
    const ts = (code: string) => new Bun.Transpiler({ loader: "ts" }).transformSync(code);
    build.onLoad({ filter: /\.svelte\.ts$/ }, async ({ path }) => ({
      contents: compileModule(ts(await Bun.file(path).text()), { generate: "server", filename: path }).js.code,
      loader: "js",
    }));
    build.onLoad({ filter: /\.svelte$/ }, async ({ path }) => {
      const processed = await preprocess(
        await Bun.file(path).text(),
        [{ script: ({ content, attributes }) => ({ code: attributes.lang === "ts" ? ts(content) : content }) }],
        { filename: path },
      );
      return { contents: compile(processed.code, { generate: "server", filename: path }).js.code, loader: "js" };
    });
  },
});

const { default: MemoryPage } = await import("./MemoryPage.svelte");

function row(over: Partial<MemoryRow> = {}): MemoryRow {
  return {
    id: "m-1",
    text: "Totals are rounded once",
    source: "learned",
    enabled: false,
    edited: false,
    sent: false,
    updatedAt: "2026-12-19T10:00:00Z",
    evidence: 0,
    status: "waiting",
    evidenceDetail: null,
    proposedBy: { flow: "review", pr: 12, prs: [] },
    fromContributor: false,
    used30d: null,
    lastUsed: null,
    scope: "src/ledger/**",
    kind: "check",
    ...over,
  };
}

function memory(entries: MemoryRow[]): Memory {
  return { repo: "northwind/ledger", entries, notSent: 0, counts: { waiting: 0, kept: 0, disabled: 0, rejected: 0 }, waitingFromPr: 0 };
}

const done = async () => true;
const html = (entries: MemoryRow[]) =>
  render(MemoryPage, { props: { memory: memory(entries), show: "waiting", onshow: () => {}, onedit: done, ondecide: done } })
    .body.replace(/<!--.*?-->/g, "");

const BULK = "Keep all from your own reviews";

function button(body: string, label: string): string {
  const found = [...body.matchAll(/<button[^>]*>(?:(?!<\/button>).)*<\/button>/gs)]
    .map(([tag]) => tag)
    .find((tag) => new RegExp(`>\\s*${label}\\s*<`).test(tag));
  expect(found).toBeDefined();
  return found ?? "";
}

describe("Memory page", () => {
  it("never preselects Keep on a contributor's item, and offers no bulk keep for one", () => {
    const body = html([row({ fromContributor: true })]);
    expect(body).toContain("From a contributor's PR");
    expect(body).not.toContain(BULK);
    expect(body).not.toContain("autofocus");
    const keep = button(body, "Keep");
    expect(keep).toContain('type="button"');
    expect(keep).not.toContain("bg-accent");
  });

  it("offers the bulk keep only where provenance names a review of your own", () => {
    expect(html([row()])).toContain(BULK);
    expect(html([row({ proposedBy: null, fromContributor: null })])).not.toContain(BULK);
    expect(html([row({ proposedBy: { flow: "review", pr: null, prs: [] } })])).not.toContain(BULK);
    expect(html([row({ status: "kept", enabled: true })])).not.toContain(BULK);
  });

  it("shows kept and disabled rows together, with kind, scope and an empty usage", () => {
    const body = html([
      row({ id: "a", status: "kept", enabled: true, source: "agent" }),
      row({ id: "b", status: "disabled", source: "setup", scope: null, kind: "skip" }),
    ]);
    expect(body).toContain("Check");
    expect(body).toContain("Skip");
    expect(body).toContain("Whole repository");
    expect(body).toContain("Agent, kept by you");
    expect(body).not.toContain("memory/");
  });
});

describe("memoryPageModel", () => {
  it("splits entries by status and reads the filter from the URL", () => {
    const view = memoryPageView(memory([row(), row({ id: "r", status: "rejected" }), row({ id: "d", status: "disabled" })]));
    expect([view.waiting.length, view.kept.length, view.rejected.length]).toEqual([1, 1, 1]);
    expect([parseShow(null), parseShow("kept"), parseShow("rejected"), parseShow("x")]).toEqual([
      "waiting",
      "kept",
      "rejected",
      "waiting",
    ]);
  });

  it("names where a proposal came from", () => {
    const items = [12, 12, 14].map((pr) => ({ pr, repeatKey: "k", disposition: "wrong" as const, recordedAt: "2026-12-19T10:00:00Z" }));
    expect(provenanceLine(row({ evidenceDetail: items }))).toBe("Proposed by Review on PR #12 · from 3 findings on PR #12, #14");
    expect(provenanceLine(row({ proposedBy: null }))).toBe("Learned from dismissed findings");
    expect(sourceLabel(row({ source: "user", evidence: 1 }))).toBe("You · dismissed and remembered why");
  });

  it("shows a dash where nothing recorded a read", () => {
    const now = Date.parse("2026-12-21T10:00:00Z");
    expect([usedLabel(row()), lastUsedLabel(row(), now)]).toEqual(["—", "—"]);
    expect([usedLabel(row({ used30d: 0 })), lastUsedLabel(row({ lastUsed: "2026-12-19T10:00:00Z" }), now)]).toEqual(["0", "2d ago"]);
  });

  it("names the GitHub votes behind an entry setup proposed", () => {
    const votes = { flow: "setup_github_feedback", pr: null, votesUp: 1, votesDown: 3, prs: [12, 19] };
    expect(provenanceLine(row({ proposedBy: votes }))).toBe("From GitHub votes at setup · voted down 3 of 4 times on PRs #12, #19");
    expect(html([row({ proposedBy: votes })])).toContain("voted down 3 of 4 times on PRs #12, #19");
    expect(provenanceLine(row({ proposedBy: { flow: "setup_github_feedback", pr: null, prs: [] } }))).toBe(
      "From GitHub votes at setup",
    );
  });

  it("names the GitHub replies and PRs behind an entry the agent pass proposed", () => {
    const replies = { flow: "github_replies", pr: null, prs: [11, 12] };
    expect(provenanceLine(row({ proposedBy: replies }))).toBe("From GitHub replies at setup · on PRs #11, #12");
    expect(provenanceLine(row({ proposedBy: { ...replies, prs: [11] } }))).toBe("From GitHub replies at setup · on PR #11");
  });
});

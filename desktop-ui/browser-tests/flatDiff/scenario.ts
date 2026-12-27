import type { FileRow } from "../../src/lib/protocol/generated/FileRow";
import type { Hunk } from "../../src/lib/protocol/generated/Hunk";

export interface ScenarioFile {
  path: string;
  hash: string;
  lines: string[];
}

export interface Scenario {
  tabs: Record<number, ScenarioFile[]>;
  refused?: string[];
}

export interface Harness {
  requests: string[][];
  requestTasks: number[];
  hold(): void;
  release(): void;
  activate(tab: number): Promise<void>;
  setFiles(tab: number, files: ScenarioFile[]): void;
  search(query: string): void;
  usages(identifier: string): void;
  startReview(): Promise<void>;
  finishReview(): void;
  reviewerFilter(): string;
  accepted(): number;
  show(shown: boolean): void;
}

export function rowOf(file: ScenarioFile, index: number): FileRow {
  return {
    path: file.path,
    status: "added",
    old_path: null,
    similarity: null,
    kind: "text",
    additions: file.lines.length,
    deletions: 0,
    reviewed: false,
    compacted: false,
    risk: null,
    risk_tier: "",
    risk_rule: null,
    finding_count: 0,
    comment_count: 0,
    question_count: 0,
    is_lazy_stub: true,
    source_index: index,
    cache_key: file.hash,
    preview_key: file.hash,
  };
}

export function hunksOf(file: ScenarioFile): Hunk[] {
  return [{
    header: `@@ -0,0 +1,${file.lines.length} @@`,
    old_start: 0,
    old_count: 0,
    new_start: 1,
    new_count: file.lines.length,
    lines: file.lines.map((text, i) => ({ old_num: null, new_num: i + 1, kind: "add" as const, text })),
  }];
}

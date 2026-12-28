import { createContext } from "svelte";
import { CommitList } from "$lib/stores/commitList.svelte";
import { DiffFileCollapse } from "$lib/stores/diffFileCollapse.svelte";
import { DiffNavStore } from "$lib/stores/diffNav.svelte";
import { DiffScrollStore } from "$lib/stores/diffScroll.svelte";
import { DiffSelection } from "$lib/stores/diffSelection.svelte";
import { ExpandedLines } from "$lib/stores/expandedLines.svelte";
import { FindingsVisibilityStore } from "$lib/stores/findingsVisibility.svelte";
import { LineCommitStore } from "$lib/stores/lineCommits.svelte";
import { ReferenceHighlight } from "$lib/stores/referenceHighlight.svelte";

export type DiffListName = "diff" | "tour";

export class DiffListState {
  constructor(readonly name: DiffListName = "diff") {}

  readonly nav = new DiffNavStore();
  readonly scroll = new DiffScrollStore();
  readonly collapse = new DiffFileCollapse();
  readonly expanded = new ExpandedLines();
  readonly highlight = new ReferenceHighlight();
  readonly selection = new DiffSelection();
  readonly lineCommits = new LineCommitStore();
  readonly findings = new FindingsVisibilityStore();
  readonly commits = new CommitList();
}

export const [getDiffList, setDiffList] = createContext<DiffListState>();

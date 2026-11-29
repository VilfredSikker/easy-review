<script lang="ts" module>
  import type { Line } from "$lib/pageTypes";
  const EMPTY_HUNK_LINES: Line[] = [];
</script>

<script lang="ts">
  import InlineFinding from "$lib/components/InlineFinding.svelte";
  import { findingReviewSide } from "$lib/diffAnnotations";
  import type { CrossFileFlatRow } from "$lib/diffRenderModel";
  import type { FlatFinding, ThreadSnapshot } from "$lib/pageTypes";
  import AnnotationSplitRow from "./AnnotationSplitRow.svelte";

  interface Props {
    row: Extract<CrossFileFlatRow, { type: "inline-finding" | "fallback-finding" }>;
    finding: FlatFinding;
    thread: ThreadSnapshot | null;
    /** Constrain the card to the old/new pane (split diff). */
    split?: boolean;
    hunkLines?: Line[];
  }
  const { row, finding, thread, split = false, hunkLines = EMPTY_HUNK_LINES }: Props = $props();
</script>

<AnnotationSplitRow identity={row.identity} {split} pane={findingReviewSide(finding, hunkLines)}>
  <InlineFinding {finding} {thread} />
</AnnotationSplitRow>

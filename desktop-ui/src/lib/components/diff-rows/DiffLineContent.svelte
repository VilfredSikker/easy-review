<script lang="ts">
  import { getDiffList } from "$lib/diffList/diffListState";
  import { correctSyntaxColor, type DiffBgKind } from "$lib/diffContrast";
  import { hasColoredSyntaxSpans } from "$lib/highlightPlan";
  import { drawnText, isLongLine } from "$lib/lineWrap";
  import { mergeWordDiffWithSyntax, type RenderSegment } from "$lib/mergeWordDiffWithSyntax";
  import { splitSegmentsByIdentifier, type RefSegment } from "$lib/referenceHighlight";
  import { themeByName } from "$lib/themes";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import type { SpanView } from "$lib/pageTypes";
  import type { Span as WordSpan } from "$lib/wordDiff";

  const { expanded: expandedLines, highlight: refHighlight } = getDiffList();

  interface Props {
    text: string;
    lineKey: string;
    path: string;
    wordSpans: WordSpan[] | null;
    syntaxSpans: SpanView[] | undefined;
    changedBgClass: string;
    /** Diff background this line renders on — drives syntax contrast correction. */
    kind: DiffBgKind;
  }
  const { text, lineKey, path, wordSpans, syntaxSpans, changedBgClass, kind }: Props = $props();

  const long = $derived(isLongLine(text));
  const expanded = $derived(long && expandedLines.has(lineKey, text));

  function showFullLine(e: MouseEvent) {
    e.stopPropagation();
    expandedLines.expand(lineKey, path, text);
  }

  const theme = $derived(themeByName(sessionResource.theme));

  const coloredSyntaxSpans = $derived(
    hasColoredSyntaxSpans(syntaxSpans) ? syntaxSpans : undefined,
  );

  const baseSegments = $derived.by((): RenderSegment[] => {
    if (long) return [{ text: expanded ? text : drawnText(text), changed: false }];
    if (wordSpans) return mergeWordDiffWithSyntax(wordSpans, coloredSyntaxSpans);
    if (coloredSyntaxSpans) {
      return coloredSyntaxSpans.map((s) => ({
        text: s.text,
        color: s.color || undefined,
        changed: false,
      }));
    }
    return [{ text, changed: false }];
  });

  // Reference highlight: when an identifier is selected, split
  // segments at matches and mark them. The store's matchOptions select
  // word-boundary (identifier click) vs substring/smart-case (Cmd+F search)
  // semantics. No-op (same array back) for lines without a match.
  const segments = $derived.by((): RefSegment[] => {
    const ident = refHighlight.identifier;
    return ident && !(long && expanded)
      ? splitSegmentsByIdentifier(baseSegments, ident, refHighlight.matchOptions)
      : baseSegments;
  });
</script>

{#each segments as seg, i (i)}
  {#if seg.changed || seg.ref || seg.color}
    <span
      class="{seg.changed ? changedBgClass : ''}{seg.ref ? ' ref-highlight' : ''}"
      style={seg.color ? `color: ${correctSyntaxColor(seg.color, theme, kind, seg.changed)}` : undefined}
    >{seg.text}</span>
  {:else}{seg.text}{/if}
{/each}{#if long && !expanded}<button
    type="button"
    class="mx-2 px-1 rounded text-accent hover:bg-hover select-none"
    title="This line is cut off to keep the diff fast"
    onclick={showFullLine}
  >… show full line ({text.length.toLocaleString("en-US")} characters)</button>{/if}

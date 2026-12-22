<script lang="ts">
  import { annotationDrafts } from "$lib/stores/annotationDrafts.svelte";
  import type { FlatFinding, ThreadView } from "$lib/pageTypes";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import PromoteModal from "$lib/components/PromoteModal.svelte";
  import EditMessageModal from "$lib/components/EditMessageModal.svelte";
  import ReplyActionBar from "$lib/components/ReplyActionBar.svelte";
  import DispositionMenu from "$lib/components/DispositionMenu.svelte";
  import { dismissArgs, dismissCommand } from "$lib/dispositions";
  import type { Disposition } from "$lib/protocol/generated/Disposition";
  import MarkdownText from "$lib/components/ui/MarkdownText.svelte";
  import { confidenceGlyph, findingMarkLabel, findingPlaceTags } from "$lib/diffAnnotations";
  import { mergeFindingReplies, type MergedReply } from "$lib/findingReplies";
  import { contributingProviderSummary } from "$lib/aiReviewAgents";
  import { FIX_APPLIED_NOTICE, fixLines, sentPromoteBody } from "$lib/findingFix";
  import { COPY_AS_PROMPT, COPY_AS_PROMPT_TITLE } from "$lib/handoff";
  import { copyAsPrompt } from "$lib/stores/copyAsPrompt";

  interface Props {
    finding: FlatFinding;
    thread?: ThreadView | null;
  }

  const { finding, thread = null }: Props = $props();
  const draft = $derived(annotationDrafts.get(pageView.current, "finding", finding.id));

  function severityColorFor(severity: FlatFinding["severity"]): string {
    if (severity === "high") return "var(--color-risk-high)";
    if (severity === "med") return "var(--color-risk-med)";
    return "var(--color-risk-low)";
  }
  const severityColor = $derived(severityColorFor(finding.severity));

  const markLabel = $derived(findingMarkLabel(finding));
  const markColor = $derived.by(() => {
    if (finding.mark === "pre-existing") return "var(--color-pre-existing)";
    if (finding.mark === "nit") return "var(--color-fg-3)";
    return severityColor;
  });

  const isPromoted = $derived(finding.promoted_to != null);

  const agentLabel = $derived(finding.agent_label ?? finding.expert_label ?? "General");
  const isProfessor = $derived(agentLabel === "Professor");
  const headerKind = $derived(isProfessor ? "Insight" : "Finding");

  /// The engine's `producers · category` tag, hidden when it only repeats the
  /// agent pill beside it.
  const lensCategory = $derived(finding.lens_category.trim());
  const providerSummary = $derived(contributingProviderSummary(finding.providers ?? []));
  const showLensCategory = $derived(
    lensCategory.length > 0 && lensCategory.toLowerCase() !== agentLabel.toLowerCase(),
  );

  function agentPillColor(label: string): string {
    if (label === "Professor") return "var(--color-emphasis)";
    if (label === "General") return "var(--color-fg-3)";
    return "var(--color-info)";
  }
  const agentPillStyle = $derived.by(() => {
    const color = agentPillColor(agentLabel);
    return `background: color-mix(in srgb, ${color} 15%, transparent); color: ${color}; border-color: color-mix(in srgb, ${color} 25%, transparent)`;
  });

  let showPromote = $state(false);
  let confirmingFix = $state(false);
  let applyingFix = $state(false);
  let fixError = $state<string | null>(null);
  let promoteError = $state<string | null>(null);
  let editMessageId = $state<string | null>(null);
  let editOrigin = $state<"finding_response" | "thread_reply" | null>(null);
  let editInitialBody = $state("");
  let replyInputEl = $state<HTMLInputElement | null>(null);

  const mergedReplies = $derived(mergeFindingReplies(finding, thread));

  // The prototype's reply box is closed until asked for; an unsent draft keeps
  // it open so switching files never hides typed text.
  let replyOpen = $state(false);
  const replyVisible = $derived(replyOpen || draft.replyText.length > 0);

  function toggleReply() {
    replyOpen = !replyOpen;
    if (replyOpen) queueMicrotask(() => replyInputEl?.focus());
  }

  function dismiss(disposition: Disposition, reason: string, remember: boolean) {
    void app.cmd(dismissCommand(disposition, reason, remember), dismissArgs(finding.id, disposition, reason));
  }
  // Resolve keeps the finding, dimmed, where Dismiss removes it (ADR 0047).
  function toggleResolved() {
    const command = finding.resolved ? "unresolve_finding" : "resolve_finding";
    void app.cmd(command, { findingId: finding.id });
  }
  function reply() {
    const body = draft.replyText.trim();
    if (!body) return;
    void app.cmd("reply_to_finding", { findingId: finding.id, body, aiAssist: false });
    draft.replyText = "";
    replyOpen = false;
  }
  async function askAi() {
    if (thread) {
      await app.cmd("ask_ai", {
        threadId: thread.id,
        prompt: "Elaborate on this and answer any question directly.",
      });
    } else {
      await app.cmd("reply_to_finding", {
        findingId: finding.id,
        body: "Elaborate on this and answer any question directly.",
        aiAssist: true,
      });
    }
  }

  function openEdit(target: MergedReply) {
    editMessageId = target.id;
    editOrigin = target.origin;
    editInitialBody = target.body_markdown;
  }

  function submitEdit(body: string) {
    if (!editMessageId || !editOrigin) return;
    const id = editMessageId;
    const origin = editOrigin;
    if (origin === "finding_response") {
      void app.cmd("update_finding_response", {
        findingId: finding.id,
        responseId: id,
        body,
      });
    } else {
      void app.cmd("update_thread_message", { id, body });
    }
    editMessageId = null;
    editOrigin = null;
  }

  async function validateWithAi() {
    await app.cmd("validate_with_ai", {
      threadId: thread?.id ?? null,
      findingId: finding.id,
    });
  }

  function deleteReply(replyId: string, origin: MergedReply["origin"]) {
    if (!replyId) return;
    if (origin === "finding_response") {
      void app.cmd("delete_finding_response", {
        findingId: finding.id,
        responseId: replyId,
      });
    } else {
      void app.cmd("delete_thread", { id: replyId });
    }
  }

  function deleteConversation() {
    void app.cmd("remove_finding_thread", { findingId: finding.id });
  }

  async function applyFix() {
    applyingFix = true;
    fixError = null;
    try {
      await app.cmd("apply_finding_fix", { findingId: finding.id }, { throwOnError: true });
      confirmingFix = false;
      app.showToast("success", FIX_APPLIED_NOTICE);
    } catch (e) {
      fixError = e instanceof Error ? e.message : String(e);
    } finally {
      applyingFix = false;
    }
  }

  async function submitPromote(body: string) {
    promoteError = null;
    try {
      await app.cmd(
        "promote_finding_to_comment",
        { findingId: finding.id, body: sentPromoteBody(body, finding.promote_body ?? "") },
        { throwOnError: true },
      );
      showPromote = false;
    } catch (e) {
      promoteError = e instanceof Error ? e.message : String(e);
    }
  }

  const targetLineLabel = $derived(
    finding.line != null ? `${finding.file}:${finding.line}` : finding.file,
  );

  function formatTimestamp(ts: string): string {
    try {
      const diff = Date.now() - new Date(ts).getTime();
      const mins = Math.floor(diff / 60000);
      const hours = Math.floor(diff / 3600000);
      if (mins < 60) return `${Math.max(mins, 0)}m`;
      if (hours < 24) return `${hours}h`;
      return `${Math.floor(diff / 86400000)}d`;
    } catch { return ts; }
  }

</script>

<div
  id="finding-{finding.id}"
  class="my-3 border border-border rounded-[9px] overflow-hidden font-sans scroll-mt-16 min-w-0 max-w-[720px] bg-surface"
  class:opacity-60={finding.resolved}
  style="border-left: 3px solid {severityColor};"
>
  <div class="px-3 py-2 border-b border-hairline flex items-center gap-2 text-xs flex-wrap">
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="shrink-0" style="color: {severityColor}"><circle cx="12" cy="12" r="10"/><path d="M8 12l3 3 5-6"/></svg>
    <span class="font-medium shrink-0" style="color: {severityColor}">{headerKind}</span>
    <span
      class="px-1.5 py-0.5 rounded-full text-[9px] font-medium border shrink-0"
      style={agentPillStyle}
      title="Review agent"
    >{agentLabel}</span>
    {#if !isProfessor}
      {#if markLabel}
        <span class="font-medium shrink-0" style="color: {markColor}">{markLabel}</span>
      {/if}
      <span class="px-1.5 py-0.5 rounded-full text-[9px] uppercase tracking-wider font-medium shrink-0" style="background: color-mix(in srgb, {severityColor} 15%, transparent); color: {severityColor}">
        {finding.severity}
      </span>
      <span
        class="px-1.5 py-0.5 rounded-full text-[9px] font-medium border border-hairline text-muted shrink-0"
        title="Confidence: {finding.confidence}"
      >{confidenceGlyph(finding.confidence)}</span>
    {/if}
    {#if finding.arbiter_verdict === "escalated"}
      <span class="px-1.5 py-0.5 rounded-full text-[9px] font-medium bg-warning/14 text-warning shrink-0" title="The verifier escalated this finding for review">Escalated</span>
    {/if}
    {#if showLensCategory}
      <span class="text-muted shrink-0">{lensCategory}</span>
    {/if}
    {#if providerSummary}
      <span class="text-muted shrink-0" title={providerSummary.title}>{providerSummary.label}</span>
    {/if}
    {#if finding.resolved}
      <span class="px-1.5 py-0.5 rounded-full text-[9px] font-medium border border-hairline text-muted shrink-0">
        resolved
      </span>
    {/if}
    {#each findingPlaceTags(finding) as tag (tag)}
      <span class="px-1.5 py-0.5 rounded-full text-[9px] font-medium border border-hairline text-muted shrink-0">{tag}</span>
    {/each}
    {#if finding.line !== null}
      <span class="text-muted">· line {finding.line}</span>
    {/if}
    <span class="ml-auto text-[10px] mono text-muted">AI</span>
  </div>

  <div class="px-3 py-2 text-sm text-fg-2 min-w-0">
    <div class="annotation-body-scroll">
      <MarkdownText text={finding.title} className="text-sm text-fg-2 {finding.resolved ? 'line-through' : ''}" />
      {#if finding.message_markdown}
        <MarkdownText text={finding.message_markdown} className="text-fg-3 mt-1" />
      {/if}
    </div>
  </div>

  {#if finding.fix}
    {@const lines = fixLines(finding.fix)}
    <div class="border-t border-hairline mono text-[12px] min-w-0 overflow-x-auto" data-testid="finding-fix">
      {#each lines.removed as line, i (i)}
        <div class="diff-del px-3 whitespace-pre"><span class="text-del-fg select-none">-</span> {line}</div>
      {/each}
      {#each lines.added as line, i (i)}
        <div class="diff-add px-3 whitespace-pre"><span class="text-add-fg select-none">+</span> {line}</div>
      {/each}
    </div>
    {#if finding.fix.applies}
      <div class="px-3 py-1.5 border-t border-hairline flex items-center gap-2 text-[11px] flex-wrap">
        {#if confirmingFix}
          <span class="text-fg-2">Replace these lines in {targetLineLabel} and mark the finding fixed?</span>
          <button type="button" onclick={applyFix} disabled={applyingFix} class="px-2 h-6 rounded-[7px] bg-accent text-on-accent disabled:opacity-60">Apply</button>
          <button type="button" onclick={() => { confirmingFix = false; fixError = null; }} class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover hover:text-fg-1">Cancel</button>
        {:else}
          <button type="button" onclick={() => (confirmingFix = true)} title="Writes this fix into your working tree after you confirm" class="px-2 h-6 rounded-[7px] border border-border bg-surface text-fg-2 hover:border-fg-3">Apply fix</button>
        {/if}
        {#if fixError}
          <span class="text-del-fg">{fixError}</span>
        {/if}
      </div>
    {/if}
  {/if}

  <div class="px-3 py-1.5 border-t border-hairline flex items-center gap-2 text-[11px] flex-wrap">
    {#if !isPromoted}
      <button type="button" onclick={() => (showPromote = true)} title="Turns this finding into a GitHub comment and removes the finding" class="px-2 h-6 rounded-[7px] border border-border bg-surface text-fg-2 hover:border-fg-3 flex items-center gap-1">
        <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>
        Promote to comment
      </button>
    {/if}
    <button type="button" onclick={toggleReply} aria-expanded={replyVisible} class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover hover:text-fg-1">Reply</button>
    <button
      type="button"
      onclick={() => void askAi()}
      title="Ask AI to elaborate on this finding"
      class="px-2 h-6 rounded-[7px] text-ai hover:bg-hover flex items-center gap-1"
    >
      <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><path d="M12 2l3 7h7l-5.5 4 2 7L12 16l-6.5 4 2-7L2 9h7z"/></svg>
      Ask AI
    </button>
    <button
      type="button"
      onclick={() => void validateWithAi()}
      title="Check this finding against the code under review (local reply, not posted to GitHub)"
      class="px-2 h-6 rounded-[7px] text-ai hover:bg-hover flex items-center gap-1"
    >
      <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><path d="M9 12l2 2 4-4"/><circle cx="12" cy="12" r="10"/></svg>
      Validate with AI
    </button>
    <button
      type="button"
      onclick={() => void copyAsPrompt([finding.id])}
      title={COPY_AS_PROMPT_TITLE}
      class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover hover:text-fg-1"
    >{COPY_AS_PROMPT}</button>
    <button
      type="button"
      onclick={toggleResolved}
      title={finding.resolved ? "Reopen this finding" : "Mark this finding resolved; it stays listed, dimmed"}
      class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover hover:text-fg-1"
    >{finding.resolved ? "Reopen" : "Resolve"}</button>
    {#if thread}
      <button
        type="button"
        onclick={() => void deleteConversation()}
        title="Remove validation / AI replies on this finding"
        class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover hover:text-del-fg"
      >Remove thread</button>
    {/if}
    <DispositionMenu resolved={finding.resolved} onanswer={dismiss} />
    <span class="ml-auto kbd">⇧R</span>
  </div>

  <!-- Validation / AI replies (finding.responses + legacy thread replies) -->
  {#if mergedReplies.length > 0}
    <div class="border-t border-hairline bg-surface">
      {#each mergedReplies as entry, i (entry.key)}
        <div class="px-3 py-2.5 flex gap-2.5 group/row {i > 0 ? 'border-t border-hairline' : ''}">
          <div class="w-6 h-6 rounded-full flex items-center justify-center shrink-0 text-[11px] font-bold {entry.kind === 'ai' ? 'bg-ai/20' : 'bg-accent text-on-accent'}">
            {#if entry.kind === "ai"}
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="text-ai"><path d="M12 2l3 7h7l-5.5 4 2 7L12 16l-6.5 4 2-7L2 9h7z"/></svg>
            {:else}
              {(entry.author || "Y")[0].toUpperCase()}
            {/if}
          </div>
          <div class="flex-1 min-w-0 {entry.kind === 'ai' ? 'border-l-2 border-ai pl-2.5' : ''}">
            <div class="text-[11px] font-mono text-muted mb-0.5">
              {#if entry.kind === "ai"}<span class="text-ai font-medium font-sans">AI</span>{:else}<span>{entry.author}</span>{/if}
              {#if entry.timestamp}<span>· {formatTimestamp(entry.timestamp)}</span>{/if}
            </div>
            {#if entry.kind === "ai" && entry.body_markdown === "…thinking"}
              <div class="text-sm text-fg-3 italic animate-pulse">…thinking</div>
            {:else}
              <div class="annotation-body-scroll">
                <MarkdownText text={entry.body_markdown} className="text-sm text-fg-2" />
              </div>
            {/if}
            {#if entry.id && entry.body_markdown !== "…thinking"}
              <ReplyActionBar
                reply={entry}
                rootThreadId={thread?.id ?? null}
                findingId={finding.id}
                isQuestion={thread?.kind === "question"}
                threadResolved={thread?.resolved ?? false}
                onEdit={entry.editable ? () => openEdit(entry) : undefined}
                onDelete={() => deleteReply(entry.id, entry.origin)}
              />
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}

  {#if replyVisible}
  <div class="px-3 py-2 border-t border-hairline flex items-center gap-2">
    <input
      bind:this={replyInputEl}
      bind:value={draft.replyText}
      onkeydown={(e) => {
        if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); reply(); }
        else if (e.key === "Escape") { draft.replyText = ""; replyOpen = false; }
      }}
      placeholder="Reply to this finding…"
      class="bg-transparent flex-1 text-[13px] outline-none placeholder:text-muted"
    />
  </div>
  {/if}

  {#if isPromoted}
    <div class="px-3 py-1.5 border-t border-hairline text-[11px] font-mono text-muted flex items-center gap-1">
      <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M5 12h14M13 6l6 6-6 6"/></svg>
      <span>Promoted to <span class="text-fg-3">#{finding.promoted_to}</span></span>
    </div>
  {/if}
</div>

<PromoteModal
  open={showPromote}
  kind="finding"
  sourceId={finding.id}
  initialBody={finding.promote_body ?? ""}
  {targetLineLabel}
  error={promoteError}
  onSubmit={submitPromote}
  onClose={() => { showPromote = false; promoteError = null; }}
/>

<EditMessageModal
  open={editMessageId != null}
  messageId={editMessageId ?? ""}
  initialBody={editInitialBody}
  onSubmit={submitEdit}
  onClose={() => (editMessageId = null)}
/>

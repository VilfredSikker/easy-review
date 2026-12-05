# Option A: floating editor over the page

Status: needs-triage — one of three options in README.md.

The spec on the `browser-implementation` branch, as written. It follows
ChatGPT's in-app browser.

## How it looks

- **Layout.** Unchanged from today. The browser is a column in the main area:
  hidden, split beside the diff (drag handle, diff share clamped between 0.35
  and 0.65), or fullscreen. Cmd+B cycles the layout and Cmd+Shift+B toggles
  fullscreen. The right panel keeps the Comments tab, where saved annotations
  are listed.
- **Toolbar.** Back, Forward, Reload or Stop, the address field, Open
  externally, Annotate, and the pane controls (ER-27). Today's Go, Refresh,
  Tips, Clear page and Clear all buttons go: Enter submits, Reload replaces
  Refresh, and the clear actions move to the annotation list's overflow menu.
- **Annotate mode.** The cursor changes and the page runtime outlines the
  target. Click selects an element; a drag of four pixels or more selects a
  region. A small native surface opens **next to the target**, clamped to the
  pane, and follows it on scroll and resize. It shows the target description,
  the note field and the capture preview. Saved notes become numbered markers
  on the page.
- **Taking control back.** Escape closes the editor and keeps the draft;
  Escape again leaves annotate mode. Hold Space uses the page; releasing it
  resumes annotating. Opening any modal parks the page and hides the editor
  surface; both return when the last modal closes.
- **Agent activity.** None on the page. Annotations reach an agent only when
  the reviewer copies, exports or sends them (ER-34, ER-35).

## Trade-offs

- **For.** The note is written beside what it is about, with no eye travel.
  It is the flow ChatGPT ships, and the spec's acceptance table already
  describes it.
- **Against.** It needs a second native surface above the page that takes
  keyboard focus, keeps its text from the page, and keeps its stacking order
  when the browser child is shown again (ER-24). That proof is the riskiest of
  the four: a "no" stops ER-25, ER-31 and everything after. Each modal, tab
  switch and pane hide then has two native surfaces to park and restore, and
  the presentation owner (ER-29) has to order them.
- **Against.** In split layout the pane is narrow; an editor of about 270 px
  next to the target covers a large share of the page it is describing.

## How it changes ER-22 to ER-31

| Task | Change |
| --- | --- |
| ER-22 parking proof | As specced, macOS only (owner decision). |
| ER-23 content world proof | As specced. |
| ER-24 editor surface proof | As specced. On the critical path. |
| ER-25 navigation, snapshot, ADR | As specced. The ADR records the editor surface chosen in ER-24. |
| ER-26 stable identity | Smaller: labels from `TabKey`, plus a generation; no persisted ID, no `tabs.json` migration (owner decision). |
| ER-27 navigation state | As specced, plus removing the Go, Refresh, Tips and clear buttons from the toolbar. |
| ER-28 message envelope | As specced. |
| ER-29 presentation and leases | As specced, macOS only. Must park and restore the editor surface with its page. |
| ER-30 page runtime | As specced. |
| ER-31 host editor and drafts | As specced, on the surface ER-24 picks. |

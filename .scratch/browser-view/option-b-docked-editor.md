# Option B: markers on the page, editor docked under it (recommended)

Status: needs-triage

One of three options in README.md; the recommended one.

The page shows only what the page runtime draws: the outline and the numbered
markers. Everything the reviewer types is shell HTML outside the page's
rectangle. It is closest to Claude's desktop Browser pane, where you select an
element on the page and the feedback goes to the chat beside it (what the
selection attaches is not documented).

## How it looks

- **Layout.** Same columns as today: hidden, split beside the diff, or
  fullscreen, with Cmd+B and Cmd+Shift+B. The browser column becomes three
  rows: the toolbar, the page, and an **annotation strip** under the page that
  is present only in annotate mode.
- **Toolbar.** As in option A: Back, Forward, Reload or Stop, address, Open
  externally, Annotate, pane controls. The clear actions move to the
  annotation list's overflow menu.
- **Annotation strip.** In annotate mode the strip shows a one-line hint
  ("Click to select, drag for a region, hold Space to use the page") and the
  count of saved notes on this page. When the reviewer selects a target, the
  strip grows into the editor: a "new" marker and the target's description, the
  note field (focused), the capture preview with Remove image and Recapture,
  and Save, Discard and Cancel. The page shrinks by the strip's height while it
  is open, so the page never sits under it, and the runtime keeps the selected
  target outlined with the same "new" marker. Storage assigns the number on
  save (ER-32), and the marker takes it then.
- **List.** Saved annotations stay in the right panel's Comments tab, where
  `UiAnnotationsCard.svelte` lists them today. Selecting one there scrolls the
  page to its marker; Copy, export and send-to-agent act on the selection in
  that list.
- **Taking control back.** As in option A. Escape in the editor keeps the
  draft and collapses the strip to its hint line; Escape again leaves annotate
  mode. Hold Space uses the page only while the page has focus; with the note
  field focused, Space types a space, and the reviewer clicks the page or
  presses Escape first. A modal parks the page; the strip is shell
  HTML, so it needs no parking and keeps its text through the modal.
- **Agent activity.** None on the page, as in option A.

## Trade-offs

- **For.** It drops the floating surface from ER-24, the proof most likely to
  fail, and with it the second native surface that every modal, tab switch and
  pane hide would otherwise have to park and restore. The editor's text lives
  in the same kind of shell field as the address bar.
- **Still to prove.** The address bar takes focus when the reviewer clicks it.
  The strip has to take focus right after a click on the page, which leaves the
  page's WKWebView as the window's first responder; a DOM `focus()` in the
  shell may not move AppKit's keyboard routing. So one native check remains:
  after a page click selects a target, keystrokes reach the strip and
  `hostile.html`'s key listeners see none. ER-22's park step already resigns
  the page as first responder, so the same call is the likely fix.
- **For.** Drafts survive modals, tab switches and pane hide with no native
  work: the strip is ordinary Svelte state bound to the host draft.
- **For.** It suits er's dense layout. In split layout a full-width strip
  under a narrow page is easier to type in than a floating card over it.
- **Against.** Eye travel. The reviewer reads the marker on the page and types
  below it. The "new" marker shown in both places ties them together.
- **Against.** Resizing the page when the strip opens changes the page's
  viewport height, which can reflow responsive layouts and move the target.
  On request (`__er_reanchor`) the page runtime reports fresh boxes (`__er_reanchor_result`), which the host writes through `update_ui_annotation_anchors` as `AnchorUpdate` records. The
  capture handshake in ER-33 waits for the page to settle, so this costs a
  re-measure; a moved target does not produce a wrong image. If reflow turns out to be a problem,
  the strip can overlay the shell area below a fixed-height page instead.
- **Against.** It moves away from the spec's "editor anchored near the
  target", so ER-31's acceptance list needs one line changed, and Vilfred has
  to accept that.

A floating editor (option A) can be added later on top of B: the draft is
host-owned in both, so only the surface that renders it changes.

## How it changes ER-22 to ER-31

| Task | Change |
| --- | --- |
| ER-22 parking proof | As specced, macOS only (owner decision). Only the page has to be parked. |
| ER-23 content world proof | As specced. |
| ER-24 editor surface proof | **Shrinks to one focus scenario**: after a page click selects a target, the shell strip takes keyboard focus and the page's key listeners receive nothing. Fold it into ER-22 (which already resigns the page as first responder) or keep ER-24 as a half-day check. The floating-surface prototype is dropped; keep it on the board unscheduled for a later floating editor. |
| ER-25 navigation, snapshot, ADR | Still waits on the focus check. The ADR records that the editor is shell HTML under the page and why. |
| ER-26 stable identity | Smaller: labels from `TabKey`, plus a generation; no persisted ID, no `tabs.json` migration (owner decision). |
| ER-27 navigation state | As specced, plus the toolbar clean-up from option A. |
| ER-28 message envelope | As specced. The runtime still reports the selected target and its geometry; the host no longer needs the anchor rectangle to place an editor, only to scroll a marker into view. |
| ER-29 presentation and leases | Smaller: one native surface per tab. Adds the page-height change when the strip opens, through the same coalesced bounds path as a pane resize. |
| ER-30 page runtime | As specced. Adds drawing a "new" marker on the selected target until save assigns its number. |
| ER-31 host editor and drafts | Smaller. The editor is a Svelte component in the browser column. Replace "opens the editor next to the target's viewport rect, clamped to the pane" and "moves with the target on scroll/resize" with "opens the annotation strip under the page, with the target outlined and numbered on the page". The rest of its acceptance list holds: Escape behaviour, drafts surviving modals and tab switches, save only on confirmed storage, the view-bucket rule, deleting the in-page composer, and `hostile.html` unable to cause a save. |

ER-33 (capture) loses one step: there is no editor surface to hide before the
snapshot, since the strip is outside the page.

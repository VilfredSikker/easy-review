# Browser view: how it should look and behave

Status: needs-triage

Vilfred picks one option before ER-26 starts.

Research for the Browser refactor (ER-22 to ER-36, GitHub issues #580-#594).
It compares how ChatGPT and Claude put a web page and an agent conversation in
one window, reads er's browser path as it is on `origin/staging`, and proposes
three designs for er's browser view. Each option file says how it changes
ER-22 to ER-31.

- [option-a-floating-editor.md](option-a-floating-editor.md): the spec as
  written. The note editor floats over the page, next to the target.
- [option-b-docked-editor.md](option-b-docked-editor.md): **recommended.**
  Markers stay on the page; the note editor is shell HTML docked under the page.
- [option-c-browser-window.md](option-c-browser-window.md): the browser moves
  to its own window. Kept as the way out if ER-22 answers "no".
- [sources.md](sources.md): every public source, with what each one supports,
  and what could not be verified.

## The question these options answer

The native page draws above the shell's HTML, so no shell element can sit on
top of it. Everything in the refactor that touches layout comes back to that
one fact: modals have to park the page (ER-22, ER-29), and an editor that
floats beside the selected element needs a second native surface (ER-24), the
riskiest proof in the set. The three options differ in how much of the view
they put over the page:

| | A: floating editor | B: docked editor | C: browser window |
| --- | --- | --- | --- |
| Where the page lives | Main column, split or fullscreen (today) | Main column, split or fullscreen (today) | Its own window |
| Where the note editor lives | Native surface over the page, beside the target | Shell strip under the page, inside the browser column | Native surface over the page, in the browser window |
| What sits over the page | Runtime outline and markers, plus the editor surface | Runtime outline and markers only | Runtime outline and markers, plus the editor surface |
| ER-24 (editor surface proof) | Needed | Shrinks to one focus check | Needed |
| ER-22 (parking proof) | Needed for modals, tab switch, pane hide | Needed for modals, tab switch, pane hide | Needed only for tab switch and window hide |
| ER-31 (host editor) | As specced | Smaller; one acceptance line changes | As specced; ER-31's spec already moves drafts into a host-owned store in the app (its step 1), so C adds no new store, only sending draft events to two windows |
| Matches | ChatGPT's in-app browser (editor in a popup window over the page) | Claude's desktop Browser pane (select an element, feedback goes to the chat) | Atlas (the browser is the window) |
| Diff and page side by side on one screen | Yes | Yes | Only if the reviewer tiles windows |

**Recommendation: B.** It drops the floating-surface half of ER-24, the proof
most likely to come back "no or only sometimes", and shrinks the rest to one
focus check: after a click on the page selects a target, the strip under the
page must take the keyboard, with the page's key listeners getting nothing. It
keeps every security property the spec wants: the
reviewer's text is typed into shell HTML the page cannot reach, the same
guarantee ER-24 would buy, without a second native surface. It reuses
the browser column and the Comments tab er already has. Its cost is eye travel:
the editor sits under the page, so the reviewer reads the numbered marker on the
page and types below it. That changes one acceptance line in ER-31 ("opens the
editor next to the target's viewport rect"), which Vilfred has to accept.
A floating editor can be added later on top of B without redoing it, because
the draft is host-owned in both. C stays in reserve: if ER-22 cannot park a page
reliably, a separate window removes the modal case, which is the hardest one.

## What the comparison showed

The four axes the lead asked about, as each product documents them. Citations
are in [sources.md](sources.md); "not documented" means no public page says.

| Axis | ChatGPT Atlas | ChatGPT in-app browser (desktop) | Claude in Chrome | Claude desktop Browser pane |
| --- | --- | --- | --- | --- |
| Layout | The browser is the app; an "Ask ChatGPT" sidebar opens beside the page | A browser panel tab beside the conversation, several tabs per conversation | Side panel that stays open while you browse | A pane beside the session, toggled with Cmd+Shift+B, draggable and resizable, can float minimised |
| Agent activity on the page | Agent mode opens tabs and clicks in the browser; injection warnings show in the panel | Agent tabs are separate and hidden, with a cursor overlay | Claude's tabs go into a coloured tab group; notifications when it needs permission or finishes | Claude takes screenshots, inspects the DOM, clicks; no on-page indicator documented |
| Taking control back | Pauses on sensitive sites; asks before purchases or sending; "pause, interrupt, or take over" (excerpt only) | Nothing sent without Send or Cmd+Enter | Approve or deny per action or per site; no stop control documented | Esc stops the response; the user can use the page directly. The cloud browser has "Take control" and "Hand back to Claude" |
| Annotation | Sidebar attaches page content; per-site "page visibility" toggle | Annotate mode: click or drag, Hold Space to use the page, editor in a popup window, numbered markers, batch send | Reads the active tab; screenshots or a captured region | "Select an element" (Cmd+Shift+S) sends visual feedback to the chat; what it attaches is not documented |

ChatGPT Atlas has been retired (OpenAI's help centre says it "no longer receives
updates"), so its help articles now return the retirement notice. The ChatGPT
desktop column comes from the static read of ChatGPT 26.1007 kept on the
`browser-implementation` branch (`internal-docs/browser-feature-refactor/reference/`).
That is a different product from Atlas and is a reverse-engineering read, not a
public source; it is the closest match to er, because it is a browser beside an
agent conversation used on local dev servers.

### What this means for er

- **er's agents do not drive the page.** er launches agent CLIs in their own
  processes; the browser shows the reviewer's running app. So "agent activity on
  the page" has nothing to show today. What reaches an agent is the reviewer's
  annotations, sent by the reviewer through Copy, export, an agent action or
  er-mcp (spec decision 8, ER-34, ER-35). None of the options adds agent-driven
  browsing. If it comes later, the seams to keep are an initiator on every
  navigation command (ER-27) and room for a control state beside the overlay
  leases (ER-29); Claude's cloud browser ("Take control" / "Hand back") is the
  pattern to copy then.
- **Taking control back** is the reviewer leaving annotate mode: Escape steps
  back one level, Hold Space uses the page for a moment, and any modal parks the
  page under a lease. All three options keep the spec's rules here.
- **Annotation is where the products differ most.** ChatGPT floats the editor
  over the page in a popup window. Claude's desktop Browser pane has the person
  select an element and sends the feedback to the chat beside it (what the
  selection attaches is not documented). Option A follows ChatGPT, option B follows
  Claude.
- **Nothing ambient.** ChatGPT adds an `<in-app-browser-context>` block to every
  prompt while the browser is open. er should not: sending is a reviewer action,
  and only the annotations the reviewer selected go out.
- **Shortcuts already line up.** er cycles the browser layout with Cmd+B and
  toggles fullscreen with Cmd+Shift+B, the same chord Claude's desktop app uses
  for its Browser pane.

## Owner decisions that override the issue specs

These hold for every option. The specs in #584, #587 and #590 predate them, so
the next worker should follow this list where the two disagree.

1. **Identity is a process-local `TabKey` plus a generation counter (ER-26).**
   The spec's persisted `tab_id: String`, its `TabDescriptor` field and the
   one-time `tabs.json` migration are dropped. On staging the view state is
   already keyed on `TabKey` (`crates/er-desktop/src/view_state.rs`, ADR 0068);
   `browser_webview.rs` still keys native pages on the tab's position
   (`review-browser-{n}`). Closing that gap, and adding the generation, is what
   is left of ER-26. Labels become `review-browser-<TabKey>`, which is unique
   for the process. The registry ER-28 needs maps a label back to its `TabKey`
   and current generation, and allocates no second tab identifier. One catch:
   `crates/er-desktop/capabilities/browser-remote.json` lists the labels one by
   one from `review-browser-0`. `TabKey` values only grow during a session, so
   that list has to become a pattern, or Windows and Linux pages (which keep
   Tauri IPC under ER-30) lose IPC after a few tabs. ER-26 already names this
   as a risk.
2. **Parking and leases are macOS only for v1 (ER-22, ER-29).** Windows and
   Linux keep today's teardown on modal and report that pages are not preserved.
3. **`ui-annotations.json` is migrated, not replaced (ER-32).** The spec's
   decision 4 ("no v1 migration", a new file, old data ignored) no longer holds.
   ER-32 has to read v1 records and write them into the v2 format. That task is
   outside ER-22 to ER-31, but it changes ER-31's save path only through the
   storage API, so none of the options below depends on it.

## How this was checked

- The branch this was written on matches `origin/staging` for
  `crates/er-desktop` and `desktop-ui`.
- The issue specs cite line numbers that have already moved: ER-22 places
  `park_tab_webview` at `browser_webview.rs:257`, and it is now further down the
  file. The option files cite modules and symbols only.
- No code was written or run. The claims about er's current behaviour come from
  reading `browser_webview.rs`, `view_state.rs`, `BrowserView.svelte`,
  `AnnotationOverlay.svelte`, `AnnotationComposer.svelte`, `UiAnnotationsCard.svelte`
  and `App.svelte`.

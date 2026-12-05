# Option C: the browser in its own window

Status: needs-triage

One of three options in README.md; held in reserve.

The spec calls a dedicated browser window "a separate product decision, outside
this implementation scope". It is written up here because it is the way out if
ER-22 cannot park a page reliably. It is closest to Atlas, where the browser is
the window and the assistant sits in it.

## How it looks

- **Layout.** A second window holds the browser: its own toolbar, the page,
  and the annotation editor. The main window keeps the diff and the right
  panel at full width. Cmd+B opens or focuses the browser window instead of
  cycling a split. The window follows the selected review tab: switching tabs
  in the main window swaps which page the browser window shows.
- **Annotation.** As in option A or B, inside the browser window. The list
  stays in the main window's Comments tab.
- **Taking control back.** As in option A. Modals in the main window never
  overlap the page, so they need no lease.
- **Agent activity.** None on the page.

## Trade-offs

- **For.** Main-window modals and the page can no longer overlap, which
  removes the case that forced today's destroy-on-modal workaround. With two
  screens, the reviewer gets the diff and the running app each at full size.
- **Against.** On one screen the reviewer loses the side-by-side split unless
  they tile the windows themselves.
- **Against.** The browser window needs its own shell document: a second
  Svelte entry, its own capability file, events routed to two windows, and
  shortcuts that work from either. Placement has to be saved and restored
  across displays with different scales.
- **Against.** Parking does not go away. The browser window still holds one
  native page per review tab and has to hide all but one, and modals opened
  inside the browser window (a confirm on Discard, say) still overlap the page.
- **Against.** The editor and the list now live in different windows, so draft
  events have to reach both. ER-31's spec already moves drafts into a
  host-owned store in the app (its step 1), so C adds no new store; the cost is
  sending draft events to two windows.

## How it changes ER-22 to ER-31

| Task | Change |
| --- | --- |
| ER-22 parking proof | Narrower: tab switch and window hide only, macOS only. The main-window modal scenarios drop out. |
| ER-23 content world proof | As specced. |
| ER-24 editor surface proof | As specced if the editor floats (option A inside the window); shrinks to option B's focus check if it docks (option B inside the window). |
| ER-25 navigation, snapshot, ADR | As specced. The ADR records the window decision. |
| ER-26 stable identity | Smaller, as in A and B, plus the browser window's own label and its lifetime. |
| ER-27 navigation state | Grows: the toolbar moves to the browser window's document, and state events go to that window. |
| ER-28 message envelope | Grows: subscribers live in two windows; routing has to target the right one. |
| ER-29 presentation and leases | Smaller for modals, larger for windows: close, minimise, move between displays, and restoring placement. |
| ER-30 page runtime | As specced. |
| ER-31 host editor and drafts | Grows slightly: ER-31's spec already moves drafts into a host-owned store in the app (its step 1), so C adds no new store, only sending draft events to two windows. |

Pick C only if ER-22 answers "no". Then re-plan ER-26 to ER-31 against it
before ER-26 starts, since three of those tasks grow.

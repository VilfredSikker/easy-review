# The er Map's selection, lens and filters live in the URL, and Escape closes them first

_Area: front-ends._

_Builds on ADRs 0161 and 0210._

## Context

The architecture explorer lets a reader select a part or a call, widen the
focus to what a part reaches or what reaches it, pick one map lens, hide
layers, dim everything a kind of finding does not name, and search. Before it,
the Architecture page kept its PR overlay, doc freshness and release compare as
fields on `ArchView`, so a reload dropped them and no link could point at them.
ADR 0161 makes the URL the source of what a page shows, and the owner asked for
no `$effect` and no global store.

## Decision

**Everything that changes what the map shows is a URL param**, read once into
a plain state value by `archState` and written back by `archRoute`. The
selection is `[[part]]` or `edge` (`from>to`), never both: a call wins, because
it names both its ends. `trace` lives only with a part. `lens` is one of `pr`,
`release` and `docs`, or absent for the plain map, so one lens shows at a time
and the PR overlay, doc freshness and release compare toggles are gone;
`pr` means something only under `lens=pr`. `ArchView` keeps the commands and
reads the lens and PR through a getter it is handed, so the page, a story and
a test can each own that state their own way.

**History follows what the reader would undo.** A selection, a trace, a lens
or a PR pushes, so Back steps through what was looked at. The layer and
finding chips and the search box replace, because a reader toggling chips or
typing does not want Back to replay each keystroke. Navigation keeps focus and
scroll (`reset: false`), so typing in the search box is not interrupted; the
box holds what is typed while it has focus, because a navigation in flight
could otherwise write an older value back over a newer keystroke.

**Escape closes the innermost thing first, and only then leaves Repo Home.**
The search list closes as its box loses focus, which the global Escape already
does to any field. After that, the page registers one Escape step with the
keyboard handler, which clears the selection; only when that step has nothing
to close does Escape go back to where the reader entered Repo Home (ADR 0161).
Later steps, the opened part and full screen, join the same step in that
order. A registration slot was chosen over a page-level listener because the
global handler listens on the window in the capture phase and leaves Repo Home
before any page listener runs.

**The camera brings a selection into view once.** A part or call selected
from the panel, the search list or a finding may sit off screen, so the
derived camera centres on it until the reader pans or zooms, then their
camera wins (ADR 0210). A lens or a hidden layer resets the camera to Fit,
because both change what is drawn where.

**Full screen is a URL param too, and the layouts read it.** `full=1`
pushes, so Back undoes it. The root layout drops the left sidebar and the
Repo Home layout drops its header and page links when the route says so; no
page reaches into a layout or a store to hide them. In full screen the panel
floats over the map's right edge and shows only with a selection. Fit leaves
room for it only when it is open at the moment of the fit, because reserving
it on every selection would move the whole map under the pointer that just
clicked a tile; a selection under the panel is brought into the open part of
the canvas instead.

**Tiles and calls are buttons inside the SVG.** Each takes focus and Enter,
so the map can be read without a pointer; a click that ends a drag selects
nothing.

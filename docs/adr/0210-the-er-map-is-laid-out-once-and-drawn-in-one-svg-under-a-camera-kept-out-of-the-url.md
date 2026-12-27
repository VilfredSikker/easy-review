# The er Map is laid out once and drawn in one SVG under a camera kept out of the URL

_Area: front-ends._

_Builds on ADRs 0130, 0158 and 0161._

## Context

The Architecture page drew the er Map as HTML tiles in one row per layer,
centred under the widest row, inside a box that scrolled sideways. A layer
with many parts made the box wider than the page, so calls ran off its side,
and every call into a tile met it at the same point, so ten calls read as one.
The design for the architecture explorer asks for a map that fills the page,
opens fitted, zooms and pans, and later dims, searches and drills, smoothly at
40 parts and 120 calls.

## Decision

**Layout is pure and runs once per map, never per frame.** `layoutMap` places
every tile and routes every call, and the camera only moves a transform over
the result. A layer becomes a band; a band wraps at six tiles a row, so the
map's width is bounded however wide a layer grows. Parts in each band are
ordered by a few barycenter sweeps over their neighbours, the ends that meet
one side of a tile are spread along it in the order of the tiles they come
from, and a call that crosses a tile bows to the side with fewest crossings.
The layout returns bounds that include its curves, which is what Fit fits.

**One SVG, with the camera as a transform on one group.** Tiles are SVG, not
HTML, so zoom scales text, lines and tiles together and costs one attribute
write. A canvas element and a graph library were rejected: the first loses
focus, hit testing and text that tests can read, the second brings its own
layout that the panel and lenses would have to fight.

**The camera is view state, not page state.** Everything that changes what
the page shows goes in the URL (ADR 0161), but zoom and pan do not: a link
that restored someone's zoom on another window size would show the wrong
place. The camera opens fitted and is fitted again whenever the layout's
bounds change; a moved camera is kept only for the bounds it was moved on.
This is a derived value, not an `$effect`.

**Inside the map the wheel zooms and a drag pans.** The page around it still
scrolls. `0` fits and `+` and `-` zoom from the window while no field or
modal has focus, because the map is the page and a reader should not have to
click into it first.

Until the protocol carries a layer's rank, a call's direction (down, up or
sideways) is read from the order of the bands, which is the order er Map
ranks the layers in.

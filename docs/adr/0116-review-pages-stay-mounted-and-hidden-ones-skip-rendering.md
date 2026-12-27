# Review pages stay mounted, and the hidden ones skip rendering

_Area: front-ends._

_Amended by ADR 0161: the Overview is an ordinary page that unmounts; only the Diff and Tour lists stay mounted, and a hidden list holds no resource keys._

The desktop's Overview and Diff share one grid cell. The Diff layer mounts hidden whenever the Overview is shown, and the Overview mounts on its first visit and then stays while the main view is the Overview or the Diff; the page not on screen gets `content-visibility: hidden` beside `visibility: hidden` and `inert`. The file tree stays mounted under the Tour and is hidden with `display: none`, and Tour and Diff share one right panel because its remount key treats a Tour as the diff it returns to. Remounting rebuilt the diff's row model, measured heights and scroll, the tree's rows and the panel's cards on every switch, and the reader lost their scroll position and open cards.

## Considered Options

- **Unmount the page that is not shown.** This costs nothing while the page is hidden, but every switch pays the whole rebuild, and the page loses its state.
- **`visibility: hidden` alone.** This keeps state, but WebKit still lays out and keeps layers for the hidden page on every rebuild.
- **`display: none` for the review layers.** The engines would throw away the layout of a large windowed diff and rebuild it on return. `content-visibility: hidden` keeps the rendering state and skips the work. The tree is small, so `display: none` is enough for it, and it gives the Tour the tree's width.

## Consequences

- WebKit without `content-visibility` (before Safari 18) falls back to `visibility: hidden`, which still pays layout and layers for the hidden page.
- A hidden page still reacts to every row-model rebuild; this decision does not make the rebuild cheaper.
- A switch between Tour and Diff that needs a `set_mode` hides the Diff layer behind a blank one until the asked mode is painted, so the page being left is never drawn under the page asked for. The wait ends when the mode paints, when the `set_mode` fails, or a few seconds after it lands without a paint.

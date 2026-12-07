# Review pages stay mounted, and the hidden ones skip rendering

_Area: front-ends._

The desktop's Overview and Diff share one grid cell. Both stay mounted once each has been shown, and the one not on screen gets `content-visibility: hidden` beside `visibility: hidden` and `inert`. The file tree stays mounted under the Tour and is hidden with `display: none`. The right panel's remount key treats a Tour as the diff it returns to, so Tour and Diff share one panel. Remounting rebuilt the diff's row model, measured heights and scroll, the tree's rows and the panel's cards on every switch. That made switching slow in WKWebView, and the reader lost their scroll position and open cards. What a mounted page still costs while hidden is its reactive work. `content-visibility` stops it costing layout and paint as well.

## Considered Options

- **Unmount the page that is not shown.** This costs nothing while the page is hidden, but every switch pays the whole rebuild, and the page loses its state.
- **`visibility: hidden` alone.** This keeps state, but WebKit still lays out and keeps layers for the hidden page on every rebuild.
- **`display: none` for the review layers.** The engines would throw away the layout of a large windowed diff and rebuild it on return. `content-visibility: hidden` keeps the rendering state and skips the work. The tree is small, so `display: none` is enough for it, and it gives the Tour the tree's width.

## Consequences

- WebKit without `content-visibility` (before Safari 18) falls back to `visibility: hidden`, which is the slower behaviour that came before.
- A hidden page still reacts to every page rebuild. Making that cheaper is the job of the rebuild, not of the mount.

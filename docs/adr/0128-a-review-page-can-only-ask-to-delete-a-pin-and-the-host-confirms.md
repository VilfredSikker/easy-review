# A review page can only ask to delete a pin, and the host confirms

_Area: front-ends._

A UI annotation's pin is drawn by the frame script inside the review page's own webview, so the click and the keys that should delete it land in the page. A page's messages reach the host as a global `browser://message` event, which any page can emit itself (ADR 0125 names the same gap). So a pin's Delete button, or ⌫ on a focused pin, only sends `__er_pin_delete` with the pin's id. The host checks that the id is a pin on the current page and shows a confirm bar in the main webview, as a row under the browser toolbar. The annotation is deleted only when that bar's Delete button is pressed.

Because a page decides when the bar appears, the bar is built so that a page cannot use the timing:

- The bar never takes focus, so a key meant for the host cannot confirm it.
- Delete does nothing for half a second after the bar appears.
- A request while a bar is up is ignored, so it neither swaps the pin nor restarts the window.
- The bar lapses after ten seconds. After it lapses or is cancelled, further requests are refused for three seconds, doubling with each dismissal until a delete goes through.
- The bar sits under the toolbar, not over it, so Back, Reload, the address bar and the annotate controls stay where they were and stay usable.

## Considered Options

- **Delete straight from the page, with an undo.** A forged message could delete any pin on the page, with no step by the user. An undo also needs a write that restores the row as it was, id and screenshot included. No such write exists, and adding one changes the stored format.
- **Show the confirm as a native menu over a `Channel`, as the browser menu does (ADR 0125).** It would take keys wherever focus is, but it needs a new command and a new permission. A bar in the host needs neither.

## Consequences

- When the page has keyboard focus, the host bar cannot take Enter: the user clicks Delete. Esc cancels from either webview.
- A hostile page can still raise the bar for one of its own pins, uninvited, and shift its own content down by the bar's height. A user who reads the bar and clicks Delete after the half second still deletes that pin. The guards stop a click or key aimed elsewhere from landing on Delete. They do not stop a deliberate click on a bar the page raised.
- The relay checks only that the sender is the active tab's child. A page in a background tab, or any webview holding `core:default`, can emit `browser://message` directly and raise the bar for a pin on the active page. This is the gap ADR 0125 names, and the same guards apply.

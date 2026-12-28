# A review page can only ask to delete a pin, and the host confirms

_Area: front-ends._
_Amended by ADR 0149: page messages are checked against their sender and reach only their own tab._
_Amended by ADR 0151: the page draws no pin of its own, so it no longer asks to delete one._
_Superseded by ADR 0152._

A UI annotation's pin is drawn by the frame script inside the review page's own webview, so the click and the keys that should delete it land in the page. A page's messages reach the host as a global `browser://message` event, which any page can emit itself (ADR 0125 names the same gap). So a pin's Delete button, or ⌫ on a focused pin, only sends `__er_pin_delete` with the pin's id. The host checks that the id is a pin on the current page and shows a confirm bar in the main webview, as a row under the browser toolbar. The annotation is deleted only when that bar's Delete button is pressed.

Because a page decides when the bar appears, and the bar pushes the page down by its height, the bar is built so that the page's timing alone cannot make a click land on Delete:

- The bar never takes focus, so a key meant for the host cannot confirm it.
- Delete stays inert until half a second after the pointer is seen at a second position inside the bar while it is up. The bar compares positions rather than reading the event's movement fields, which WebKit may leave at zero. A bar that appears under a resting cursor stays inert until the cursor moves.
- A page request while a bar is up is ignored, so it neither swaps the pin nor restarts the window.
- The bar lapses after ten seconds. Whenever a page-raised bar ends without a delete (it lapses, the user presses Keep or Esc, the page cancels it), page requests are refused for three seconds, doubling with each such end until a delete goes through. Otherwise a page could watch for the bar to close and raise it again at once. A pin that leaves the page does not count, and neither does a bar that ended before any pointer event reached it: its repeat rate is then not capped by the refusal, which is acceptable because the bar takes no focus and Delete stays inert until the pointer has been in it for half a second. Requests from the host's own overlay skip the refusal, and their bars do not count either. A refused request shows "Try again in Ns" by the pin.
- The bar sits under the toolbar, not over it, so the toolbar's controls stay where they were.

## Considered Options

- **Delete straight from the page, with an undo.** A forged message could delete any pin on the page, with no step by the user. An undo also needs a write that restores the row as it was, id and screenshot included. No such write exists, and adding one changes the stored format.
- **Show the confirm as a native menu over a `Channel`, as the browser menu does (ADR 0125).** It would take keys wherever focus is, but it needs a new command and a new permission. A bar in the host needs neither.

## Consequences

- When the page has keyboard focus, the host bar cannot take Enter: the user clicks Delete. Esc cancels from either webview.
- A hostile page can still raise the bar for one of its own pins, uninvited, and shift its own content under it. A user who moves the pointer onto the bar and clicks Delete after the half second still deletes that pin. That includes a user who keeps moving toward a control the page drew where Delete now is. The guards stop a resting cursor, a key, or a click that comes as the bar appears from landing on Delete. They do not stop a click that comes after the pointer has moved over the bar for half a second.
- The relay checks only that the sender is the active tab's child. A page in a background tab, or any webview holding `core:default`, can emit `browser://message` directly and raise the bar for a pin on the active page. This is the gap ADR 0125 names, and the same guards apply.

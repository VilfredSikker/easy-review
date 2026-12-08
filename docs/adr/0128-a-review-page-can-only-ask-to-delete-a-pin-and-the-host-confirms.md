# A review page can only ask to delete a pin, and the host confirms

_Area: front-ends._

A UI annotation's pin is drawn by the frame script inside the review page's own webview, so the click and the keys that should delete it land in the page. A page's messages reach the host as a global `browser://message` event, which any page can emit itself (ADR 0125 names the same gap). So a pin's Delete button, or ⌫ on a focused pin, only sends `__er_pin_delete` with the pin's id. The host checks that the id is a pin on the current page and shows a confirm bar over the browser toolbar, in the main webview. The annotation is deleted only when that bar's Delete button is pressed. The bar lapses after ten seconds, and Esc cancels it from either webview.

## Considered Options

- **Delete straight from the page, with an undo.** A forged message could delete any pin on the page, with no step by the user. An undo also needs a write that restores the row as it was, id and screenshot included. No such write exists, and adding one changes the stored format.
- **Show the confirm as a native menu over a `Channel`, as the browser menu does (ADR 0125).** It would take keys wherever focus is, but it needs a new command and a new permission. A bar in the host needs neither.

## Consequences

- When the page has keyboard focus, the host bar cannot take Enter: the user clicks Delete, or clicks into the host first. Esc still cancels from the page.
- A page can still show the bar for one of its own pins, uninvited. That only asks the user a question; it cannot delete anything.

# A destructive click confirms in the page, because native confirm does nothing in the webview

_Area: front-ends._

`window.confirm()` in the Tauri webview shows no dialog and returns false. Code that guarded a delete with it aborted the delete without a word, which is how deleting a thread with replies stopped working.

## Decision

- **A destructive action asks twice, in place.** The first click arms the control and changes its label or title to say a second click confirms; the second click does it. The armed state lapses after a few seconds, so a stray later click does not delete. No desktop code calls `confirm()`, `alert()` or `prompt()`.
- **The control confirms, not the store.** A store action that destroys something, such as deleting an arena run, does it without asking. Each caller brings the two-step confirm, so the same action can be confirmed in one place and run directly from a place that already asked.
- **Nothing to destroy, nothing to arm.** A click that would clear nothing returns before arming, so the next click is not taken as a confirmation.

## Consequences

- A new caller of a destructive store action has to bring its own confirmation; the store will not stop it.
- `ConfirmGate` (`desktop-ui/src/lib/confirmGate.ts`) holds the armed state and its lapse, and the settings pages wrap it for keyed rows. The thread and arena history deletes still keep their own timer. They follow the same shape and can move onto the gate.

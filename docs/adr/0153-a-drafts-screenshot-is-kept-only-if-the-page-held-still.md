# A draft's screenshot is taken by the host and kept only if the page held still

_Area: front-ends._

_Amends ADR 0152._

A browser note once got its picture from the screen-share prompt (`getDisplayMedia`). The reviewer had to choose a screen, and the crop assumed that the screen matched the app window. Now the host takes the picture itself. When a draft opens, the strip asks Rust to capture it. Rust asks the page runtime to hide everything but the draft's outline and its number, snapshots the review child with WebKit's `takeSnapshot` (the ER-25 proof), crops around the target with 32 CSS px of context, and holds the PNG on the draft until save. The save writes the asset, then the record, in one store write (ADR 0150).

**The picture is admitted only if the page held still.** A screenshot attached to the wrong target misleads the agent more than no screenshot. So the coordinator freezes the draft's document and id, and the runtime counts geometry changes in `geometry_rev`: a scroll, a resize, a visual-viewport change, a mutation inside or around the target, and any change in the measured target, marker, viewport or scroll between two measurements. Rust measures before the snapshot, then asks the runtime to measure again after the snapshot. It keeps the picture only if the document, the draft and `geometry_rev` are unchanged. Otherwise the draft records "The page changed during the capture", and Recapture measures again from scratch. Rust always sends `clear_capture`, whatever happened. The runtime also clears itself after 8 s, in case the host died mid-capture.

**The page never names the reason.** A skip from the page or an error from WebKit, the crop or the asset check becomes one of a fixed set of reasons, so no page text and no path reaches the stored note.

**Only the host drives capture mode.** `prepare_capture` and `clear_capture` are host messages, but `browser_send_to_page` refuses them, so the main webview cannot hide the markers on its own. The runtime's `capture_ready` reply goes to the waiting coordinator and is never emitted to the shell.

**The preview reaches the shell through the asset resource.** `browser_asset(tab, asset_id)` serves a draft's held image before it is saved, and the stored one afterwards, under the same id. The bytes never pass through the page webview.

Platforms without a snapshot (Windows and Linux) mark the draft `unsupported`, and the strip says "Screenshot unavailable on this platform". The note still saves, with that reason recorded.

## Considered Options

- **Trust one measurement taken before the snapshot.** A scroll that lands while WebKit renders would go unnoticed. The second measurement costs two animation frames.
- **Retry automatically when the page moved.** That could loop on a page that animates. The reviewer presses Recapture instead.
- **Keep the screen-share capture.** It needed a prompt, it could include other windows, and its crop guessed the window's place on the screen.

## Consequences

- The marker number in the picture is the bucket's `next_number` when the capture ran. If another note saves first, the picture shows a number one lower than the note gets.
- A page that keeps mutating inside the target never yields a picture. Its notes save without one.

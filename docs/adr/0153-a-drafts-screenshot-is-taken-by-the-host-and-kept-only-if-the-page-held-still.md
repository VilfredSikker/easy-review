# A draft's screenshot is taken by the host and kept only if the page held still

_Area: front-ends._

_Amends ADR 0152._

A browser note once got its picture from the screen-share prompt (`getDisplayMedia`). The reviewer had to choose a screen, and the crop assumed that the screen matched the app window. Now the host takes the picture itself. When a draft opens, the strip asks Rust to capture it. Rust asks the page runtime to hide everything but the draft's outline and its number, snapshots the review child with WebKit's `takeSnapshot`, crops around the target with 32 CSS px of context, and holds the PNG on the draft until save. The save writes the asset, then the record, in one store write (ADR 0150).

The crop assumes that a snapshot with the default rect is exactly the child's visible page, `innerWidth` × `innerHeight` CSS px at the backing scale. ER-25's proof found that, but it is not yet shown in this build: it holds once ER-25's Mac run passes with this code and shows the default snapshot rect equal to `innerWidth` × `innerHeight`. Until then the crop checks the snapshot's aspect against the viewport the runtime reported, and a snapshot that does not match is refused as "The page changed during the capture" rather than cropped.

The runtime reports rects in CSS px of the top viewport. The crop scales them by the snapshot's width over the viewport's width, so the stored `ImageCapture.crop` is in image px while its `marker` stays in CSS px, and `scale` converts one to the other.

**The picture shows the draft's own target.** `prepare_capture` names the target the draft holds: its locator, or for a region the rect the reviewer dragged. The runtime resolves the locator itself, not the page's current selection, so a later click or a cleared selection does not change what is pictured. A region is pinned when it is selected, with the page's scroll at that moment, so after a scroll the runtime pictures the same part of the document. The runtime reports that scroll with the region, the draft keeps it, and `prepare_capture` names it, so two regions with the same rect drawn at different scrolls are never swapped. A target that no longer resolves, or a region the runtime never pinned, is refused.

**The picture is admitted only if the page held still.** A screenshot attached to the wrong target misleads the agent more than no screenshot. So the coordinator freezes the draft's document, its id and its capture ticket, and the runtime counts geometry changes in `geometry_rev`: a scroll, a resize, a visual-viewport change, a mutation inside or around the target, and any change in the measured target, marker, viewport or scroll between two measurements. Rust measures before the snapshot, then asks the runtime to measure again after the snapshot. It keeps the picture only if the document, the draft, the ticket and `geometry_rev` are unchanged. Otherwise the draft records "The page changed during the capture", and Recapture measures again from scratch. Rust always sends `clear_capture`, whatever happened. The runtime also clears itself after 8 s, in case the host died mid-capture. The saved note's geometry (target rect, viewport, scroll, device scale and zoom) all comes from that one measurement.

**A newer capture retires an older one.** Replacing the target, discarding the draft or pressing Recapture starts a new ticket, so the older run sees it lost the tab and stops, and its late result is dropped. The runtime retires a request once a newer one takes capture mode or it is cleared, so an older run's second `prepare_capture` cannot take capture mode back.

**The page never names the reason.** A skip from the page or an error from WebKit, the crop or the asset check becomes one of a fixed set of reasons, so no page text and no path reaches the stored note.

**Only the host drives capture mode.** `prepare_capture` and `clear_capture` are host messages, but `browser_send_to_page` refuses them, so the main webview cannot hide the markers on its own. The runtime's `capture_ready` reply goes to the waiting coordinator and is never emitted to the shell.

**The preview reaches the shell through the asset resource.** `browser_asset(tab, asset_id)` serves a draft's held image before it is saved, and the stored one afterwards, under the same id. The bytes never pass through the page webview.

Platforms without a snapshot (Windows and Linux) mark the draft `unsupported`, and the strip says "Screenshot unavailable on this platform". The note still saves, with that reason recorded.

## Considered Options

- **Trust one measurement taken before the snapshot.** A scroll that lands while WebKit renders would go unnoticed. The second measurement costs two animation frames.
- **Measure the page's current selection.** A click on another element while the draft is open would crop that element onto this note.
- **Retry automatically when the page moved.** That could loop on a page that animates. The reviewer presses Recapture instead.
- **Keep the screen-share capture.** It needed a prompt, it could include other windows, and its crop guessed the window's place on the screen.

## Consequences

- The marker number in the picture is the bucket's `next_number` when the capture ran. If another note saves first, the picture shows a lower number than the note gets, so the save drops the picture and records "The note number changed". The store makes that check in the write that assigns the number, under its scope lock, so a note saved between the check and the write cannot slip a wrong number into a picture. Recapture before saving gives the right number.
- Save waits while a capture runs, for at most the 5 s budget.
- A page that keeps mutating inside the target never yields a picture. Its notes save without one.

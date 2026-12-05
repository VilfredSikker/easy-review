# Browser native proof log

All results remain pending until observed in a real macOS Tauri window.

## T02 parking

Environment: macOS ______, Mac model ______, display scale ______, Tauri 2.12.5, wry 0.57.1, objc2 0.6.5, objc2-app-kit 0.3.2, objc2-web-kit 0.3.2 (from `Cargo.lock`). Date ______.

Result: pending. Observations: pending.

The probe is `browser_probe_park` in `crates/er-desktop/src/browser_native.rs`. It exists in debug builds on macOS only. A release build has no such command. It keeps the existing WKWebView and reports its address as `nativeIdentity`. A matching address alone does not prove the document survived. `fixtureUrl` creates one dedicated `parking-proof` child in the main window, so the product's own modal teardown does not close it.

Variants:

- `HideOnly`: hides the child.
- `HideAndResign`: also moves first responder to the window content view and shrinks the child to a 1x1 frame.
- `Detach`: also removes the child from its superview, and puts it back at its old stacking position on unpark.

### Run (repository root, macOS)

```bash
LOCK=~/.claude/scripts/locked.sh
REPO=$(git rev-parse --show-toplevel)
"$LOCK" "$REPO" env CARGO_TARGET_DIR=target/desktop cargo check --locked -p er-desktop
"$LOCK" "$REPO" env CARGO_TARGET_DIR=target/desktop cargo test --locked -p er-desktop browser_native
"$LOCK" "$REPO" env CARGO_TARGET_DIR=target/desktop cargo check --locked --release -p er-desktop
"$LOCK" "$REPO" just clippy
bun tests/fixtures/browser/serve.ts
# In another terminal:
./scripts/tauri-dev.sh
```

In the main shell's devtools console:

```javascript
const invoke = (args) => __TAURI_INTERNALS__.invoke('browser_probe_park', args);
let fixtureUrl = 'http://localhost:5173/landing.html';
const probe = (variant, park) => invoke({tabIdx: 0, variant, park, fixtureUrl});
const closeChild = () => invoke({tabIdx: 0, variant: 'HideOnly', park: false, close: true});
await probe('HideOnly', false);
```

The first call creates the child. Later calls with the same `fixtureUrl` select it without navigating. Keep the window size fixed during a run. Run one variant at a time and write its name where the steps say VARIANT. Check that `nativeIdentity` stays the same in every reply.

### Scenario steps

Prepare (before S1, S2, S3, S4, S6, and again after any `closeChild()`):

1. Run `await closeChild()`, `fixtureUrl = 'http://localhost:5173/landing.html'`, then `await probe('HideOnly', false)`. The child shows `landing.html`.
2. In the child, click the `form` link. `form.html` loads and Back now has an entry.
3. Type `alpha` in the Text field and `beta` in the Notes field. Scroll the page halfway. Write down `#doc-id`, the scroll position and the text.
4. Click into the Text field so it has focus.

S1. Parked child gets no clicks or keys; the shell underneath does.
1. Prepare. Run `await probe('VARIANT', true)`. Note `parked`, `hidden`, `attached` in the reply.
2. Click and type on the area where the child was. Click a shell control under it.
3. Pass: the shell control reacts, nothing is typed into the page, and the page shows no click. Unpark with `await probe('VARIANT', false)` and look for typed text or a click in the child.

S2. A real modal and a nested modal receive input while parked.
Setup: the shell must be on a diff scope (All changes, Unstaged or Staged) with no file paths selected in the Arena Launcher. Otherwise "Selected" shows an error toast and no picker opens (`ArenaLauncher.svelte:223-232`, `AiReviewFilesModal.svelte:158-166`). The palette does not autofocus its search field, so letter keys are jumps (`a` opens the AI menu, `r` starts a review). Press `/` (or click the search field) before every typing step.
1. Prepare. Run `await probe('VARIANT', true)`.
2. Single modal: press Cmd+K (Ctrl+K off macOS) to open the command palette, a `ModalShell` modal. Press `/` to focus search and type `rev`: the list filters. Press the Down and Up arrow keys: the selection moves. Press Escape: the query clears and the palette stays open. Click the "Actions" row (clicking a search result would run it and close the palette): its submenu opens. Press Escape: it goes back to the root list. Press Escape again: the palette closes.
3. Nested modal: press Cmd+K, press `/`, type `arena`, make sure "Open AI review arena" is highlighted (arrow keys), press Enter. The palette closes and the Arena Launcher opens. Click the "Selected" scope button: the launcher stays open and the file picker (`AiReviewFilesModal`) opens on top. Click a file row, press Escape to close the picker, then press Escape or click the close button to close the launcher.
4. Run `await probe('VARIANT', false)`.
5. Pass: each modal took every click, key and Escape it was given, and the child received none.

S3. Unpark keeps the document.
1. Prepare. Run `await probe('VARIANT', true)`, wait 10 seconds, then `await probe('VARIANT', false)`.
2. Compare `#doc-id`, Text and Notes values, scroll position against the notes from Prepare. Do this before step 3: going Back loads `landing.html`, which generates a new `#doc-id`.
3. Click Back in the child's history (or run `history.back()` in the child devtools). Pass: `#doc-id`, text and scroll were unchanged after unpark (step 2), and Back goes to `landing.html`.

S4. 50 quick cycles.
1. Prepare. Paste `for (let i = 0; i < 50; i++) { await probe('VARIANT', true); await probe('VARIANT', false); }`.
2. Pass: no crash, `nativeIdentity` unchanged, no error, the main window keeps focus where you left it, and the child still takes clicks and typing. Then repeat S3 steps 2 and 3, in that order.

S5. The page's native dialog.
1. Run `await closeChild()`. Run `fixtureUrl = 'http://localhost:5173/dialog.html'` and run `await probe('HideOnly', false)`.
2. In the child, click Open dialog so the native dialog is open.
3. Run `await probe('VARIANT', true)`, then `await probe('VARIANT', false)`.
4. Pass: the dialog is still open, its Close button works, and the page takes input afterwards.

S6. Another app and back while parked.
1. Prepare. Run `await probe('VARIANT', true)`.
2. Switch to another app, type and click there, then switch back with Cmd-Tab.
3. Click and type over the child area. Run `await probe('VARIANT', false)`.
4. Pass: no input reached the page while parked, the shell kept focus after switching back, and the document is intact after unpark.

A scenario that passes only after a timer, a retry, a second unpark or a manual click to restore focus is **no**. A crash, a stolen focus or an intermittent failure is **no**. Repeat each passing scenario at least twice before writing **yes**. Do not guess: write **unknown** and say why.

### Results

HideOnly
- [ ] S1 no clicks or keys reach the page. Result: ______
- [ ] S2 modal and nested modal take input. Result: ______
- [ ] S3 document, text, scroll and Back survive. Result: ______
- [ ] S4 50 quick cycles. Result: ______
- [ ] S5 native dialog survives. Result: ______
- [ ] S6 other app and back. Result: ______

HideAndResign
- [ ] S1 no clicks or keys reach the page. Result: ______
- [ ] S2 modal and nested modal take input. Result: ______
- [ ] S3 document, text, scroll and Back survive. Result: ______
- [ ] S4 50 quick cycles. Result: ______
- [ ] S5 native dialog survives. Result: ______
- [ ] S6 other app and back. Result: ______

Detach
- [ ] S1 no clicks or keys reach the page. Result: ______
- [ ] S2 modal and nested modal take input. Result: ______
- [ ] S3 document, text, scroll and Back survive. Result: ______
- [ ] S4 50 quick cycles. Result: ______
- [ ] S5 native dialog survives. Result: ______
- [ ] S6 other app and back. Result: ______

Decision: ______ (a yes names one variant that passed all six scenarios more than once).

## T03 content world

Environment: macOS version, Tauri 2.x.y, wry x.y.z, Mac model

Result: pending

Observations: pending

## T04 editor surface

Environment: macOS version, Tauri 2.x.y, wry x.y.z, Mac model

Result: pending

Observations: pending

## T05 navigation, capture, data store

Environment: macOS version, Tauri 2.x.y, wry x.y.z, Mac model

Result: pending

Observations: pending

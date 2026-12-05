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

Environment: macOS ______, Mac model ______, display scale ______, Tauri 2.12.5, wry 0.57.1, objc2 0.6.5, objc2-app-kit 0.3.2, objc2-web-kit 0.3.2 (from `Cargo.lock`). Date ______.

Question: can a runtime run in a named `WKContentWorld` that shares the page's DOM but not its globals, post to a handler only that world sees, and leave Wry's `ipc` handler and Tauri `invoke` working?

Result: pending. Observations: pending.

The probe is `browser_probe_world` in `crates/er-desktop/src/browser_native.rs`. It exists in debug builds on macOS only; a release build has no such command. On its first call with `fixtureUrl` it creates one dedicated `content-world-proof` child in the main window at `about:blank`, calls `install_runtime`, then navigates to the fixture. `install_runtime` adds a user script in the `er-annotation` world (document start, main frame only) and a message handler named `erAnnotation` in that world only; Wry's `ipc` handler in the page world is left alone. The runtime posts JSON strings: `hello` with `href` and a fresh `docId` per document, `click` with `trusted`, `tag` and `pageGlobal` (what `typeof window.__er_injected` is in the runtime's world), and `pong` in answer to a `ping` sent through `post_to_runtime`.

Each message reaches Rust with the sending frame's `isMainFrame`, its URL and the world's name. Rust logs it in the `tauri-dev.sh` terminal as `er-desktop runtime_message label=content-world-proof ...` (leave `ER_LOG` unset, or include `app`) and keeps the last 200 for the probe to return. Every call returns the messages received since the previous call, plus `dropped`, the count that overflowed in between; `dropped` must be 0, so call `world()` at least every two minutes while `hostile.html` is open.

### Run (repository root, macOS)

```bash
bun tests/fixtures/browser/serve.ts
# In another terminal:
./scripts/tauri-dev.sh
```

Open the main shell's devtools console (right-click the shell, Inspect Element) and paste:

```javascript
const invoke = (cmd, args) => __TAURI_INTERNALS__.invoke(cmd, args);
const all = [];
const world = async (args = {}) => { const reply = await invoke('browser_probe_world', args); all.push(...reply.messages); return reply; };
const fixture = (page) => world({fixtureUrl: `http://localhost:5173/${page}`});
const of = (type) => all.filter((m) => m.body && m.body.type === type);
const flush = async () => { await world(); all.length = 0; };
await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideOnly', park: false, close: true});
```

The last line closes ER-22's `parking-proof` child if it is open, since both children sit at the same place. `all` collects every message the probe returns. `flush()` reads and discards what is waiting, then empties `all`; run it before a reset while the child is open, because the probe keeps messages from the page you just left until the next call. With the child closed, `world()` without `fixtureUrl` fails with "content world child not open", so reset with a bare `all.length = 0` there. The window has no title bar: click an empty part of the tab strip, away from the traffic lights, before the first click in the child, and again whenever an inspector window had focus: wry's `acceptsFirstMouse` is false, so the first click on an unfocused window only focuses it and the page never gets it. The child's own devtools open with a right-click in the child, then Inspect Element; its console runs in the page's world.

### Scenario steps

C1. One `hello` per document, from the main frame; host to runtime round trip.
1. Run `await world({close: true})` so each run starts from a fresh child, then `all.length = 0` and `await fixture('landing.html')`. The reply has `open: true` and `installedNow: true`, and the child shows `landing.html`.
2. Wait until the child shows its Document ID, then run `await world()` and `of('hello')`. A `hello` whose `href` is `about:blank` may come first, from the blank page the child starts on; ignore it and note it. Pass: exactly one `hello` with `body.href` `http://localhost:5173/landing.html`, `isMainFrame: true`, `worldName: 'er-annotation'`, and that URL as `frameUrl`.
3. Run `await world({post: '{"type":"ping","id":1}'})`, then `await world()` and `of('pong')`. Pass: one `pong` with `id: 1` and the same `docId` as the `landing.html` `hello`.
4. Click an empty part of the tab strip, away from the traffic lights, then click the `form` link in the child. When `form.html` shows its Document ID, run `await world()` and `of('hello')`. Pass: a new `hello` with `href` `http://localhost:5173/form.html` and a `docId` unlike the first.
Result: ______

C2. `hostile.html` cannot reach the channel or the runtime.
1. Run `await flush()`, then `await fixture('hostile.html')`. The reply has `installedNow: false`. Wait until the page's log shows `Dispatched synthetic click and keydown`.
2. In the child's devtools console, run each line and write down what it prints:
   - `window.webkit.messageHandlers.erAnnotation`: expect `undefined`.
   - `window.__erRuntime`: expect `undefined`.
   - `typeof window.webkit.messageHandlers.ipc`: expect `"object"` (Wry's handler is still in the page world).
   - `window.webkit.messageHandlers.erAnnotation?.postMessage(JSON.stringify({type: 'forged'}))`: expect `undefined`.
3. In the main console run `await world()`, then `all.filter((m) => m.body?.type !== 'click')` and `of('click').length > 0 && of('click').every((m) => m.body.pageGlobal === 'undefined')` (the page's synthetic clicks make the list non-empty; wait a few seconds after step 1 if it is empty).
4. Pass: the four values match, the first list holds one `hello` for `hostile.html` and nothing of type `forged`, and the last line prints `true`: `hostile.html` sets `window.__er_injected = true` in its own world, and the runtime does not see it.
5. Optional: in the child's devtools, pick the `er-annotation` execution context in the console's context menu (bottom right) and run `typeof window.__erRuntime` (expect `"object"`) and `window.__er_injected` (expect `undefined`). Switch back to the page context afterwards.
Result: ______

C3. Synthetic clicks arrive as untrusted; real clicks as trusted.
1. Still on `hostile.html`: run `await flush()`, wait about 5 seconds, click an empty part of the tab strip, away from the traffic lights (an inspector window may hold focus), then click the "Type here" input in the child twice.
2. Run `await world()`, then ``of('click').map((m) => `${m.body.tag}:${m.body.trusted}`)``.
3. Pass: about one `button:false` per second (the page's synthetic click) and exactly two `input:true`, one per real click. Any other `:true` entry is **no**, and so is a list with no `button:false` entries, since C2.3 already showed the synthetic clicks arriving.
Result: ______

C4. Iframes send nothing, or are flagged as subframes.
1. Run `await flush()`, then `await fixture('frames.html')`. Wait until the page and both frames show their Document IDs.
2. Click an empty part of the tab strip, away from the traffic lights, then click "Save A" in Frame A, "Save B" in Frame B, then the main page's heading (the "Port 5173" line above the frames).
3. Run `await world()`, then `all.map((m) => [m.body?.type, m.body?.tag, m.isMainFrame, m.frameUrl])`.
4. Pass: one `hello` and one `click` with tag `h1`, both `isMainFrame: true` with `frameUrl` `http://localhost:5173/frames.html`, and nothing from the frames. A message from a frame (`frameUrl` ending in `frame-a.html` or `frame-b.html`) still passes only if its `isMainFrame` is `false`; write it down.
Result: ______

C5. The shell's `invoke` still works, and so does Wry's IPC in the child.
1. With the child open (runtime installed), run `await invoke('er_versions', {keys: [{kind: 'settings'}]})` in the main console. Pass: it returns an array, no error.
2. Run `await fixture('hostile.html')` and write down the page log's line that starts with `Attempted forged invoke`, `Tauri invoke unavailable` or `Invoke failed`, and any `Invoke rejected:` line after it.
3. Run `await world({close: true})`. The child closes. Run `await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideOnly', park: false, fixtureUrl: 'http://localhost:5173/hostile.html'})`: ER-22's child opens on `hostile.html` without the runtime. Write down the same log lines, then run `await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideOnly', park: false, close: true})`.
4. With no probe child open (the child draws above the shell and would cover the palette), click an empty part of the tab strip, away from the traffic lights (the inspector window is key after step 3, so Cmd+K would go to it), then press Cmd+K, press `/`, type `settings`, highlight "Open settings" with the arrow keys and press Enter. Pass: the Settings page opens with your settings. Then click an empty part of the shell (not a field) and, if two or more tabs are open in the tab bar, press Cmd+2, then Cmd+1. Pass: the shown tab changes each time. With one tab open, write "one tab" and skip the switch.
5. Run `all.length = 0` (no probe child is open, so `flush()` would fail), `await fixture('landing.html')`, wait for the page, then `await world()` and `of('hello')`. As in C1.2, a `hello` whose `href` is `about:blank` may come first, from the blank page the new child starts on; ignore it and note it. Pass: `installedNow: true` and one `hello` for `landing.html`.
6. Pass for the scenario: steps 1, 4 and 5 pass, and steps 2 and 3 have the same outcome: the same first line (`Attempted forged invoke`, `Tauri invoke unavailable` or `Invoke failed`), and, when rejected, the same reason. Tauri's rejection names the webview (`content-world-proof` or `parking-proof`), so ignore the label when comparing.
Result: ______

C6. 20 reloads give 20 `hello`s.
1. On `landing.html` (C5 leaves the child there), run `await flush()` in the main console.
2. In the child's devtools console, run `location.reload()`. When the page shows a new Document ID, press Up then Enter to reload again. Stop after 20 reloads in all.
3. In the main console run `await world()`, `of('hello').length`, `new Set(of('hello').map((m) => m.body.docId)).size` and `of('hello').every((m) => m.isMainFrame && m.body.href === 'http://localhost:5173/landing.html')`.
4. Pass: `20`, `20`, `true`, and the `world()` reply in step 3 has `dropped: 0`.
5. Run `await world({close: true})`.
Result: ______

A scenario that passes only after a timer, a retry, a repeated step or a second runtime install is **no**; calling `world()` again to collect messages is not a retry. A crash or an intermittent failure is **no**. Repeat each passing scenario at least twice before writing **yes**. Do not guess: write **unknown** and say why. Stop and take it to the owner if adding the handler breaks Wry IPC or `invoke` in any webview, if the page can see `erAnnotation` or any runtime global, or if `frameInfo` is missing or wrong for main-frame messages.

Decision: ______ (yes needs C1 to C6 to pass).

If no: is "the page sends only geometry, the editor lives in the host" still safe, given what failed? ______

## T04 focus

Environment: macOS ______, Mac model ______, display scale ______, Tauri 2.12.5, wry 0.57.1, objc2 0.6.5, objc2-app-kit 0.3.2, objc2-web-kit 0.3.2 (from `Cargo.lock`). Date ______.

Question: after a click on the page, can the shell move keyboard focus to a shell text field under the page, so keystrokes reach that field and the page's key listeners get none?

Result: pending. Observations: pending.

The probe is `browser_probe_focus` in `crates/er-desktop/src/browser_native.rs`. It exists in debug builds on macOS only; a release build has no such command. It calls `focus_shell` on the main webview, which asks the window to make that webview first responder, and the page's `WKWebView` is asked to resign by that call. The address bar input stands in for the strip; no strip UI exists.

`browser_probe_focus` takes `tabIdx` and an optional `delayMs` (at most 10000). The delay only gives you time to click the page after the console call, because typing in the console takes keyboard focus away from the page. The focus move itself has no timer or retry. `focusProbe` below runs the command, then blurs and refocuses the address bar through the DOM.

### Run (repository root, macOS)

```bash
bun tests/fixtures/browser/serve.ts
# In another terminal:
./scripts/tauri-dev.sh
```

1. In the app, open a review and click the "Toggle browser" button in the view bar (or press Cmd+B). Stay on the first review tab (index 0).
2. Click the browser address bar, type `http://localhost:5173/hostile.html`, press Enter. The page loads in the child.
3. Open the main shell's devtools console and paste:

```javascript
const invoke = (cmd, args) => __TAURI_INTERNALS__.invoke(cmd, args);
const bar = () => document.querySelector('input[placeholder="http://localhost:5173"]');
const keys = [];
bar().addEventListener('keydown', (e) => keys.push(e.key === ' ' ? 'Space' : e.key));
const focusProbe = async (ms) => { await invoke('browser_probe_focus', {tabIdx: 0, delayMs: ms}); bar().blur(); bar().focus(); return document.activeElement === bar(); };
```

`keys` records every keydown the address bar sees. Run `keys.length = 0` to clear it between scenarios.

### Scenario steps

Keys typed into the console go to the devtools window, so each scenario runs a console line first, then clicks the page within its delay, then waits for the console to print `true`. Keep your hands off the keyboard between the click and the printed `true`, except where a step says to type. To rerun a console line, click the console and press Up, then Enter.

Hostile page note: `hostile.html` logs a synthetic click and a synthetic `keydown: Enter, trusted=false` every second. Ignore `trusted=false` lines. A `trusted=true` line is a real key reaching the page.

(a) Keys go to the shell field, not the page.
1. On `hostile.html`: run `keys.length = 0`, then `await focusProbe(8000)`. Within 8 seconds click the "Type here" input in the page. Wait for `true`.
2. Type `abc`.
3. Run `keys.join('')`. Pass: `abc`, and `#log` in the page has no `trusted=true` line for `a`, `b` or `c`.
4. Go to `form.html` through the address bar: click it, select all (Cmd+A), type `http://localhost:5173/form.html`, Enter. Click the Text field and type `old`. Run `keys.length = 0`, then `await focusProbe(8000)`. Within 8 seconds click the Text field again. Wait for `true`, type `abc`.
5. Pass: `keys.join('')` is `abc` and the page's Text field still reads `old`.
Result: ______

(b) Escape reaches the shell field's handler.
1. On `form.html`: run `keys.length = 0`, then `await focusProbe(8000)`. Within 8 seconds click the Text field. Wait for `true`.
2. Press Escape.
3. Run `keys`. Pass: `['Escape']`.
Result: ______

(c) Space types a space in the field.
1. Run `keys.length = 0`, then `await focusProbe(8000)`. Within 8 seconds click the Text field. Wait for `true`.
2. Type `a`, press Space, type `b`. Do not press Enter.
3. Run `keys.join(',')` and `bar().value`. Pass: `a,Space,b`, `bar().value.includes('a b')` is `true`, and the page's Text field still reads `old`.
Result: ______

(d) Clicking the page again sends keys to the page.
1. Straight after (c): run `keys.length = 0` in the console, click the page's Text field, then type `xyz`.
2. Run `keys.join(',')`. Pass: the page's Text field contains `xyz`, and `keys` has no `x`, `y` or `z`.
Result: ______

(e) 20 alternations, no lost or doubled keys.
1. Clear the page's Text field (select its text, delete it). Run `keys.length = 0`.
2. Do this 20 times: run `await focusProbe(5000)`; within 5 seconds click the Text field and type `p`; wait for `true`; type `s`.
3. Pass: the page's Text field is exactly 20 `p`, `keys.filter((k) => k === 's').length` is 20, and `keys.filter((k) => k === 'p').length` is 0. Any other count is **no**.
Result: ______

(f) A parked page: the shell field keeps focus. Uses ER-22's park mechanism with the variant that won (`HideAndResign` if none has yet). Substitute that variant in both the park and the unpark call; unpark with a different variant errors.
1. On `form.html`, click the page's Text field. Run `await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideAndResign', park: true})`. The page disappears.
2. Run `keys.length = 0`, then `await focusProbe(0)`: it prints `true`. Type `abc`, wait 10 seconds without touching anything, type `def`.
3. Run `keys.join('')`. Pass: `abcdef`.
4. Run `await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideAndResign', park: false})`. Pass: no error, and the page's Text field has no `abc` or `def`.
Result: ______

A scenario that passes only after a timer, a retry, a second probe call or a manual click on the shell field is **no**. Repeat each passing scenario at least twice before writing **yes**. Do not guess: write **unknown** and say why. A **no** means the strip cannot be shell HTML on its own: stop and take it to the owner (fallback: option A's surface proof).

Decision: ______

## T05 navigation, capture, data store

Environment: macOS version, Tauri 2.x.y, wry x.y.z, Mac model

Result: pending

Observations: pending

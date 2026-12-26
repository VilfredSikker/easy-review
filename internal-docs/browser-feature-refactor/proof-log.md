# Browser native proof log

All results remain pending until observed in a real macOS Tauri window.

ER-29 removed `browser_probe_park`, which lived in `crates/er-desktop/src/browser_native.rs`, and its `parking-proof` child; the parking mechanism now lives in the presentation owner. Run the steps below that call `browser_probe_park` from `goal/browser-rebuild` at commit `03cc113b6`, the last one that has it.

## T02 parking

Environment: macOS ______, Mac model ______, display scale ______, Tauri 2.12.5, wry 0.57.1, objc2 0.6.5, objc2-app-kit 0.3.2, objc2-web-kit 0.3.2 (from `Cargo.lock`). Date ______.

Result: pending. Observations: pending.

The probe is `browser_probe_park` in `crates/er-desktop/src/browser_native.rs`. It is compiled in debug builds on macOS only (`cfg(all(debug_assertions, target_os = "macos"))`). A release build has no such command. It keeps the existing WKWebView and reports its address as `nativeIdentity`. A matching address alone does not prove the document survived. `fixtureUrl` creates one dedicated `parking-proof` child in the main window, so the product's own modal teardown does not close it.

Variants:

- `HideOnly`: hides the child.
- `HideAndResign`: also moves first responder to the window content view and shrinks the child to a 1x1 frame.
- `Detach`: also removes the child from its superview, and puts it back at its old stacking position on unpark.

### Run (repository root, macOS)

```bash
CARGO_TARGET_DIR=target/desktop cargo check --locked -p er-desktop
CARGO_TARGET_DIR=target/desktop cargo test --locked -p er-desktop browser_native
CARGO_TARGET_DIR=target/desktop cargo check --locked --release -p er-desktop
just clippy
bun tests/fixtures/browser/serve.ts
# In another terminal:
./scripts/tauri-dev.sh
```

Open a review of a repository with at least three changed files. With the browser hidden, click the "Diff" tab in the view bar (it shows the label, the file count and the key hint 3; its tooltip reads "Diff (3)"), so the "Changed files" tree shows. Make sure the left panel is open: if it is closed, click the icon whose tooltip reads "Toggle left panel [[" at the left end of the tab strip. Make sure the "Changed files" tree is expanded, not a narrow rail: if it is a rail, click its chevron button whose tooltip reads "Show file tree". The area under the hidden title bar is part of the window, so points below are measured from the window's top-left corner.

Open the main shell's devtools console (right-click the shell, then Inspect Element) and paste:

```javascript
const invoke = (args) => __TAURI_INTERNALS__.invoke('browser_probe_park', args);
let fixtureUrl = 'http://localhost:5173/landing.html';
const probe = (variant, park) => invoke({tabIdx: 0, variant, park, fixtureUrl});
const closeChild = () => invoke({tabIdx: 0, variant: 'HideOnly', park: false, close: true});
await probe('HideOnly', false);
```

The first call creates the child. Later calls with the same `fixtureUrl` select it without navigating. Keep the window size fixed during a run. The window has no title bar: click an empty part of the tab strip, away from the traffic lights, before the first click or key in the shell, and again whenever a devtools window had focus. The first click on an unfocused window only focuses it. The child's own devtools open with a right-click in the child, then Inspect Element; its console runs in the page. Run one variant at a time and write its name where the steps say VARIANT. Check that `nativeIdentity` stays the same in every reply.

### Scenario steps

Prepare (before S1, S2, S3, S4, S6, and again after any `closeChild()`):

1. Run `await closeChild()`, `fixtureUrl = 'http://localhost:5173/landing.html'`, then `await probe('HideOnly', false)`. The child shows `landing.html`.
2. Click an empty part of the tab strip, then click the `form` link in the child. `form.html` loads and Back now has an entry.
3. Type `alpha` in the Text field and `beta` in the Notes field.
4. Open the child's devtools (right-click in the child, then Inspect Element). In its console run `scrollTo(0, 1000)`, then run `[document.querySelector('#doc-id').textContent, scrollY, document.querySelector('#text').value, document.querySelector('#notes').value]`. Write down the four values.
5. Click an empty part of the tab strip, then click into the Text field so it has focus.

S1. Parked child gets no clicks or keys; the shell underneath does.
1. Prepare. In the child's devtools console run `window.seen = []; for (const t of ['mousedown', 'click', 'keydown', 'input']) addEventListener(t, () => seen.push(t), true)`. Click an empty part of the tab strip, then click into the Text field again. Run `seen.length = 0` in the child's console, then click an empty part of the tab strip. In the main console run `await probe('VARIANT', true)`. Note `parked`, `hidden`, `attached` in the reply.
2. Click an empty part of the tab strip. Click and type on the area where the child was (240 to 840 points across, 120 to 520 down, from the window's top-left corner). Click a file name in the "Changed files" tree that lies inside that area (with the left panel open the tree runs from about x=284 to x=540; its first rows start around y=230 to 300), away from the small "Mark as reviewed" checkbox at the row's left edge. If the rows there are folders (they only collapse), click a file row below them; if no file row lies inside the area, use a review with more files.
3. Pass: the clicked file row shows the selected state (highlighted background, accent left border, semibold name), nothing is typed into the page, and the page saw no click or key. Unpark with `await probe('VARIANT', false)`. In the child's devtools console run `seen` and `document.querySelector('#text').value`. Pass: `seen` is `[]` and the Text field still reads `alpha`. If the child's devtools window closed while parked, write **unknown** and say so.

S2. A real modal and a nested modal receive input while parked.
Setup: the shell must be on a diff scope (All changes, Unstaged or Staged) with no file paths selected in the Arena Launcher. Otherwise "Selected" shows an error toast and no picker opens (`ArenaLauncher.svelte:223-232`, `AiReviewFilesModal.svelte:158-166`). The palette does not autofocus its search field, so letter keys are jumps (`a` opens the AI menu, `r` starts a review). Press `/` (or click the search field) before every typing step.
1. Prepare. Run `await probe('VARIANT', true)`.
2. Single modal: press Cmd+K (Ctrl+K off macOS) to open the command palette, a `ModalShell` modal. Press `/` to focus search and type `rev`: the list filters. Press the Down and Up arrow keys: the selection moves. Press Escape: the query clears and the palette stays open. Click the "Actions" row (clicking a search result would run it and close the palette): its submenu opens. Press Escape: it goes back to the root list. Press Escape again: the palette closes.
3. Nested modal: press Cmd+K, press `/`, type `arena`, make sure "Open AI review arena" is highlighted (arrow keys), press Enter. The palette closes and the Arena Launcher opens. Click the "Selected" scope button: the launcher stays open and the file picker (`AiReviewFilesModal`) opens on top. Click a file row, press Escape to close the picker, then press Escape or click the close button to close the launcher.
4. Run `await probe('VARIANT', false)`.
5. Pass: each modal took every click, key and Escape it was given, and the child received none.

S3. Unpark keeps the document.
1. Prepare. Run `await probe('VARIANT', true)`, wait 10 seconds, then `await probe('VARIANT', false)`.
2. In the child's devtools console (right-click in the child, then Inspect Element, if it is not open) run `[document.querySelector('#doc-id').textContent, scrollY, document.querySelector('#text').value, document.querySelector('#notes').value]`. Compare it with the four values from Prepare step 4. Do this before step 3: going Back loads `landing.html`, which generates a new `#doc-id`.
3. In the child's devtools console run `history.back()`. Pass: `#doc-id`, text and scroll were unchanged after unpark (step 2), and Back goes to `landing.html`.

S4. 50 quick cycles.
1. Prepare. Paste `for (let i = 0; i < 50; i++) { await probe('VARIANT', true); await probe('VARIANT', false); }`.
2. Pass: no crash, `nativeIdentity` unchanged and no error. Then click an empty part of the tab strip and press Cmd+K: the command palette opens on the first press. Press Escape. Click the child's Text field and type `x`: an `x` appears in it. Then repeat S3 steps 2 and 3, in that order.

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

The probe is `browser_probe_world` in `crates/er-desktop/src/browser_native.rs`. It is compiled in debug builds on macOS only (`cfg(all(debug_assertions, target_os = "macos"))`); a release build has no such command. On its first call with `fixtureUrl` it creates one dedicated `content-world-proof` child in the main window at `about:blank`, calls `install_runtime`, then navigates to the fixture. `install_runtime` adds a user script in the `er-annotation` world (document start, main frame only) and a message handler named `erAnnotation` in that world only; Wry's `ipc` handler in the page world is left alone. The runtime posts JSON strings: `hello` with `href` and a fresh `docId` per document, `click` with `trusted`, `tag` and `pageGlobal` (what `typeof window.__er_injected` is in the runtime's world), and `pong` in answer to a `ping` sent through `post_to_runtime`.

Each message reaches Rust with the sending frame's `isMainFrame`, its URL and the world's name. Rust logs it in the `tauri-dev.sh` terminal as `er-desktop runtime_message label=content-world-proof ...` (leave `ER_LOG` unset, or include `app`) and keeps the last 200 for the probe to return. Every call returns the messages received since the previous call, plus `dropped`, the count that overflowed in between; `dropped` must be 0, so call `world()` at least every two minutes while `hostile.html` is open.

### Run (repository root, macOS)

```bash
bun tests/fixtures/browser/serve.ts
# In another terminal:
./scripts/tauri-dev.sh
```

This is a fresh launch: if the app is still running from an earlier section, quit it with Cmd+Q and start it again as above, so the `const` names below are not already declared. Open the main shell's devtools console (right-click the shell, Inspect Element) and paste:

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
1. Still on `hostile.html`: run `await flush(); var t0 = Date.now()`, click an empty part of the tab strip, away from the traffic lights (an inspector window may hold focus), then click the "Type here" input in the child twice. Wait until at least 10 seconds have passed since `flush()`. If step 2 later reports `t0` undefined, run steps 1 and 2 again with both lines pasted together.
2. Paste and run this as one line: `await world(); var secs = (Date.now() - t0) / 1000; [secs, of('click').filter((m) => m.body.tag === 'button' && m.body.trusted === false).length, of('click').filter((m) => m.body.trusted).map((m) => m.body.tag)]`.
3. Pass: the page fires one synthetic click per second, so the second number is between `secs - 1` and `secs + 1` (for example 9 to 11 for 10 seconds), and the third is exactly `['input', 'input']`, one per real click. Any other trusted entry is **no**, and so is a count outside that range.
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

The probe is `browser_probe_focus` in `crates/er-desktop/src/browser_native.rs`. It is compiled in debug builds on macOS only (`cfg(all(debug_assertions, target_os = "macos"))`); a release build has no such command. It calls `focus_shell` on the main webview, which asks the window to make that webview first responder, and the page's `WKWebView` is asked to resign by that call. The address bar input stands in for the strip; no strip UI exists.

`browser_probe_focus` takes `tabIdx` and an optional `delayMs` (at most 10000). The delay only gives you time to click the page after the console call, because typing in the console takes keyboard focus away from the page. The focus move itself has no timer or retry. `focusProbe` below runs the command, then blurs and refocuses the address bar through the DOM.

### Run (repository root, macOS)

```bash
bun tests/fixtures/browser/serve.ts
# In another terminal:
./scripts/tauri-dev.sh
```

1. Start from a fresh launch: if the app is still running from an earlier section, quit it with Cmd+Q and start it again as above, so the `const` names below are not already declared. In the app, open a review and stay on the first review tab (index 0). The browser starts hidden. Click an empty part of the tab strip, away from the traffic lights (the window has no title bar, and the first click on an unfocused window only focuses it). Then click the split-pane icon in the view bar whose tooltip reads "Browser split (⌘B)", or press Cmd+B once. The browser opens beside the diff. A second Cmd+B goes to fullscreen and a third back to hidden. Clicking the icon while the browser is split hides it.
2. Click the browser address bar, type `http://localhost:5173/hostile.html`, press Enter. The page loads in the child.
3. Open the main shell's devtools console (right-click the shell, then Inspect Element) and paste:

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
2. Repeat this round 20 times: run `await focusProbe(5000)`; within 5 seconds click the Text field and type `p`; wait for the console to print `true`; type `s`. After each round, write a tick if it printed `true`, or a cross if it printed `false` or an error.
3. Write the count of crosses. Pass: no crosses, the page's Text field is exactly 20 `p`, `keys.filter((k) => k === 's').length` is 20, and `keys.filter((k) => k === 'p').length` is 0. Any other count is **no**.
Result: ______

(f) A parked page: the shell field keeps focus. Uses ER-22's park mechanism with the variant that won (`HideAndResign` if none has yet). Substitute that variant in both the park and the unpark call; unpark with a different variant errors.
1. On `form.html`, click the page's Text field. Run `await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideAndResign', park: true})`. The page disappears.
2. Run `keys.length = 0`, then `await focusProbe(0)`: it prints `true`. Type `abc`, wait 10 seconds without touching anything, type `def`.
3. Run `keys.join('')`. Pass: `abcdef`.
4. Run `await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideAndResign', park: false})`. Pass: no error, and the page's Text field has no `abc` or `def`.
Result: ______

A scenario that passes only after a timer, a retry, a second probe call or a manual click on the shell field is **no**. Repeat each passing scenario at least twice before writing **yes**. Do not guess: write **unknown** and say why. A **no** means the strip cannot be shell HTML on its own: stop and take it to the owner (fallback: option A's surface proof).

Decision: ______

## T05 navigation, snapshot, data store

Environment: macOS ______, Mac model ______, display scale ______, Tauri 2.12.5, wry 0.57.1, objc2 0.6.5, objc2-app-kit 0.3.2, objc2-web-kit 0.3.2 (from `Cargo.lock`). Date ______.

Questions:

1. Can the backend observe navigation (URL, loading, title, failure, Back and Forward availability) without replacing Wry's delegates?
2. Can it snapshot exactly the page, with an outline drawn by the content world runtime, at the right pixel scale?
3. Do cookies persist across a restart and across review tabs?

Result: pending. Observations: pending.

The probes are `browser_probe_nav` and `browser_probe_snapshot` in `crates/er-desktop/src/browser_native.rs`. The module itself is compiled in every macOS build, because the review browser's navigation watch and page steps live there; only these two probe commands are gated to debug builds on macOS (`cfg(all(debug_assertions, target_os = "macos"))`), so a release build has no such commands.

`browser_probe_nav` takes `url`, `action` (`back`, `forward` or `stop`), `close` and `tabIdx`. Its first call with `url` creates one dedicated `navigation-proof` child in the main window at `about:blank`, registers key-value observers on its `WKWebView` for `URL`, `title`, `loading`, `canGoBack`, `canGoForward` and `estimatedProgress`, then navigates to `url`. Wry's navigation and UI delegates are left alone. The child is built with Tauri's `on_page_load`, `on_navigation`, `on_new_window` (which denies every popup) and `on_document_title_changed`. `url` may be any `http` URL on `localhost` or `127.0.0.1`, on any port. Every call returns the events recorded since the previous call, plus `dropped` (must be 0), and the child's `state`: URL, title, loading, Back and Forward availability, the back and forward list lengths, and whether its `WKWebsiteDataStore` is persistent and is the default store. With `tabIdx` it only reads the `state` of that review tab's browser child.

Each event has `atMs` (milliseconds on a clock that starts with the probe's first use), `source` and `name`: `kvo` with the property as `name` and its new value; `pageLoad` with `started` or `finished` and the URL; `navigation` with `request` and the URL; `newWindow` with `denied` and the URL; `title` with `changed` and the title. Rust also logs each one in the `tauri-dev.sh` terminal as `er-desktop nav_event ...` (leave `ER_LOG` unset, or include `app`).

`browser_probe_snapshot` takes `label` (`content-world-proof`, `parking-proof`, `navigation-proof` or `review-browser-<key>-<generation>`) and `zoom`. With `zoom` it only sets that child's page zoom (0.5 to 3) and returns `image: null`. Without it, it snapshots the child's visible bounds as a PNG, writes it to a temp file, and returns the image's pixel `width` and `height`, the child's `boundsWidth` and `boundsHeight` in points, the window's `backingScale`, the file `path` and the PNG as `pngBase64`. A snapshot WebKit has not delivered within 10 seconds fails with a `Timeout` error.

The ER-23 runtime in `content-world-proof` now also takes `{"type":"outline","selector":"h1"}`: it draws a 2 px magenta frame 2 px outside the element, replacing any earlier frame, and posts `outlined` with the frame's `box` in CSS pixels, `innerWidth`, `innerHeight` and `devicePixelRatio`.

### Run (repository root, macOS)

```bash
bun tests/fixtures/browser/serve.ts
# In another terminal:
./scripts/tauri-dev.sh
```

Run T05 in a fresh app launch, since the console lines below reuse names from T03 and T04: if the app is still running from an earlier section, quit it with Cmd+Q and start it again as above, so the `const` names below are not already declared. Open the main shell's devtools console (right-click the shell, Inspect Element) and paste:

```javascript
const invoke = (cmd, args) => __TAURI_INTERNALS__.invoke(cmd, args);
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const at = (path, port = 5173) => `http://localhost:${port}${path}`;
const log = [];
const nav = async (args = {}) => { const reply = await invoke('browser_probe_nav', args); log.push(...reply.events); return reply; };
const steps = () => log.filter((e) => e.name !== 'estimatedProgress').map((e) => `${e.atMs} ${e.source} ${e.name} ${JSON.stringify(e.value)}`);
const reset = async () => { await nav(); log.length = 0; };
const msgs = [];
const world = async (args = {}) => { const reply = await invoke('browser_probe_world', args); msgs.push(...reply.messages); return reply; };
const outlined = () => msgs.map((m) => m.body).filter((b) => b && b.type === 'outlined').at(-1);
const snap = (label, zoom) => invoke('browser_probe_snapshot', zoom === undefined ? {label} : {label, zoom});
const magenta = async (b64) => { const img = new Image(); img.src = `data:image/png;base64,${b64}`; await img.decode(); const canvas = document.createElement('canvas'); canvas.width = img.naturalWidth; canvas.height = img.naturalHeight; const ctx = canvas.getContext('2d'); ctx.drawImage(img, 0, 0); const px = ctx.getImageData(0, 0, canvas.width, canvas.height).data; let box = null; for (let y = 0; y < canvas.height; y++) for (let x = 0; x < canvas.width; x++) { const i = (y * canvas.width + x) * 4; if (px[i] > 200 && px[i + 1] < 100 && px[i + 2] > 200) box = box ? {left: Math.min(box.left, x), top: Math.min(box.top, y), right: Math.max(box.right, x), bottom: Math.max(box.bottom, y)} : {left: x, top: y, right: x, bottom: y}; } return box && {left: box.left, top: box.top, width: box.right - box.left + 1, height: box.bottom - box.top + 1}; };
const expected = (o, k) => ({left: Math.round(o.box.left * k), top: Math.round(o.box.top * k), width: Math.round(o.box.width * k), height: Math.round(o.box.height * k)});
const parkProbe = (variant, park) => invoke('browser_probe_park', {tabIdx: 0, variant, park, fixtureUrl: at('/landing.html')});
let shot = null;
let o = null;
let k = null;
await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideOnly', park: false, close: true});
await world({close: true});
```

The last two lines close ER-22's and ER-23's children if they are open, since every probe child sits at the same place. `log` collects every navigation event; `steps()` lists them without the many `estimatedProgress` lines (read `log` for those). `reset()` reads and discards what is waiting, then empties `log`; it needs the navigation child open, so after `nav({close: true})` reset with a bare `log.length = 0`. "Wait for the page" means the child shows that page's Document ID. The window has no title bar: click an empty part of the tab strip, away from the traffic lights, before the first click in a child, and again whenever an inspector window had focus, since the first click on an unfocused window only focuses it.

### Scenario steps: navigation (question 1)

For each scenario, write down the `steps()` lines and the `state` it asks for under Observations.

N1. Redirect chain.
1. Run `await nav({close: true})`, `log.length = 0`, then `await nav({url: at('/landing.html')})`. The reply has `open: true` and `observedNow: true`. Wait for the page.
2. Run `await reset()`, then `await nav({url: at('/redirect/chain')})`. Wait until the child shows `landing.html` with a new Document ID.
3. Run `await nav()`, `steps()` and `(await nav()).state`.
4. Pass: the last `kvo URL` is `"http://localhost:5173/landing.html"`, the last `kvo loading` is `false`, `state.url` is the same URL and `state.loading` is `false`, and the list holds `navigation request` and `pageLoad started` and `finished` events next to the `kvo` ones (Wry's delegates still run). Write down whether `/redirect/chain` and `/redirect/path` appear as `kvo URL` or `navigation request` values.
Result: ______

N2. Cross-origin redirect.
1. Run `await reset()`, then `await nav({url: at('/redirect/origin')})`. Wait until the child shows `Port 5173 · http://127.0.0.1:5173`.
2. Run `await nav()`, `steps()` and `(await nav()).state`.
3. Pass: the last `kvo URL` and `state.url` are `http://127.0.0.1:5173/landing.html`, and `state.loading` is `false`.
Result: ______

N3. Same-document navigation on `spa.html`.
1. Run `await nav({url: at('/spa.html')})` and wait for the page. Write down the Document ID. Run `await reset()`.
2. Click an empty part of the tab strip, away from the traffic lights, then click Push, Replace and Hash in the child, in that order.
3. Run `await nav()`, `steps()` and `(await nav()).state`.
4. Pass: `kvo URL` events end in `?route=a`, then `?route=b`, then `?route=b#/route-b`; the Document ID is unchanged; there is no `kvo loading` with `true` and no `pageLoad started`. Write down any `navigation request` lines.
Result: ______

N4. Failure: an HTTP 404 and a refused port.
1. In a terminal run `lsof -i :5999`: it must print nothing (nothing listens on port 5999).
2. Run `await nav({url: at('/landing.html')})`, wait for the page, run `await reset()`, then `await nav({url: at('/status/404')})`. Wait until the child shows `Fixture status 404`. Run `await nav()`, `steps()` and `(await nav()).state`.
3. Run `await reset()`, then `await nav({url: 'http://localhost:5999/'})`, then `await pause(5000)`. Run `await nav()`, `steps()` and `(await nav()).state`, and write down what the child shows.
4. Compare both with N1's sequence and write down every signal that differs: a missing or extra `pageLoad finished`, the final `kvo URL` and `state.url`, `title`, `loading`, `canGoBack`, `backCount`.
5. Pass: at least one of those signals tells the refused port from a finished load, without reading the page. If none does, Q1 is **partial**: record it. A 404 is a finished HTTP load; record whether any signal marks it.
Result: ______

N5. Back and Forward availability after three loads.
1. Run `await nav({close: true})`, `log.length = 0`, then `await nav({url: at('/landing.html')})` and wait for the page, `await nav({url: at('/form.html')})` and wait, `await nav({url: at('/spa.html')})` and wait.
2. Run `(await nav()).state`. Pass: `url` is `spa.html`, `canGoBack: true`, `canGoForward: false`, `forwardCount: 0`. Write down `backCount` (2, or 3 if the starting `about:blank` counts).
3. Run `await reset()`, then `(await nav({action: 'back'})).went`: `true`. Wait for `form.html`. Run `(await nav()).state` and `steps()`. Pass: `url` is `form.html`, `canGoBack: true`, `canGoForward: true`, `forwardCount: 1`, and `steps()` has a `kvo canGoForward true`.
4. Run `await reset()`, `(await nav({action: 'back'})).went`, wait for `landing.html`, then `(await nav()).state`. Pass: `url` is `landing.html`, `canGoForward: true`, `forwardCount: 2`, and `canGoBack` is `true` exactly when `backCount` is above 0.
5. Run `await reset()`, `(await nav({action: 'forward'})).went`, wait for `form.html`, `(await nav({action: 'forward'})).went`, wait for `spa.html`, then `(await nav()).state` and `steps()`. Pass: `url` is `spa.html`, `canGoForward: false`, `forwardCount: 0`, and `steps()` has a `kvo canGoForward false`.
Result: ______

N6. Stop during a slow load.
1. Run `await nav({url: at('/landing.html')})`, wait for the page, and write down the Document ID. Run `await reset()`.
2. Run `await nav({url: at('/slow?ms=5000')}); await pause(1000); await nav({action: 'stop'});` as one line.
3. Run `await pause(6000)`, then `(await nav()).state` and `steps()`.
4. Pass: after the 6 seconds the child still shows `landing.html` with the same Document ID, `state.loading` is `false`, and the last `kvo loading` is `false`. Write down `state.url` and whether any `kvo URL` named `/slow`.
Result: ______

N7. A port change is a real navigation.
1. Run `await nav({url: at('/landing.html')})`, wait for the page, and write down the Document ID. Run `await reset()`.
2. Run `await nav({url: at('/landing.html', 3000)})`. Wait until the child shows `Port 3000`.
3. Run `await nav()` and `steps()`.
4. Pass: `navigation request`, `pageLoad started` and `pageLoad finished` for `http://localhost:3000/landing.html`, a `kvo URL` with that URL, and a new Document ID.
5. Optional, for `on_new_window`: run `await reset()`, then `await nav({url: at('/popup.html')})` and wait for the page. Click an empty part of the tab strip, away from the traffic lights, then click Open popup and Open new tab in the child. Wait until the child's timer line no longer reads "Timer scheduled", then run `await nav()` and `steps()`. Write down the `newWindow denied` lines, the child's "Timer popup" line, and whether any window opened.
Result: ______

### Scenario steps: snapshot (question 2)

Use a Retina display. Keep the window size fixed and do not scroll the child during a scenario. Do not use Cmd+= or Cmd+-; set the child's zoom with `snap`.

P1. Snapshot at 100 %.
1. Run `await nav({close: true})`, then `await world({fixtureUrl: at('/landing.html')})` (`installedNow: true`) and wait for the page. Run `await snap('content-world-proof', 1)`.
2. Run `msgs.length = 0`, `await world({post: '{"type":"outline","selector":"h1"}'})`, then `await world()` and `outlined()`. Pass: `found: true`, and the child shows a magenta frame around the `Port 5173` heading. If `outlined()` is `undefined`, run `await world()` and `outlined()` once more; collecting messages is not a retry.
3. Run `shot = (await snap('content-world-proof')).image; o = outlined(); k = shot.width / o.innerWidth; [shot.width, shot.height, o.innerWidth, o.innerHeight, k, shot.height / o.innerHeight, shot.backingScale, o.devicePixelRatio, shot.boundsWidth, shot.boundsHeight]`. The fifth and sixth numbers are the image's pixels per CSS pixel, across and down. Pass: they are within 0.01 of each other and of `shot.backingScale` times the zoom (1 here). Write down all ten; `devicePixelRatio` is recorded, not judged.
4. Run `[await magenta(shot.pngBase64), expected(o, k)]`. Pass: `left`, `top`, `width` and `height` of the first object are each within 2 px of the second.
5. Run `shot.path`, then in a terminal `open` that path. Pass: the image holds the page and its magenta frame only: no tab strip, traffic lights or other shell UI.
Result: ______

P2. Snapshot at 125 %.
1. Run `await snap('content-world-proof', 1.25)`. The page in the child redraws larger.
2. Repeat P1 steps 2 to 5. The runtime replaces the old frame with one around the heading at its new size.
3. Run `await snap('content-world-proof', 1)`.
4. Pass: as for P1, with the zoom at 1.25, so both scales are within 0.01 of `shot.backingScale * 1.25`.
Result: ______

P3. Snapshot while parked. There is no pass rule: record what happens for each variant.
1. Run `await world({close: true})`, then `await parkProbe('HideOnly', false)`. ER-22's `parking-proof` child opens on `landing.html`. Wait for the page.
2. For each VARIANT of `HideOnly`, `HideAndResign` and `Detach`, in turn: run `await parkProbe('VARIANT', true)`, then `await snap('parking-proof').then((r) => [r.image.width, r.image.height, r.image.boundsWidth, r.image.boundsHeight, r.image.path], (e) => e)`, then `await parkProbe('VARIANT', false)`. Open any path in a terminal with `open`. Write down the numbers and what the image shows (the page, blank, or a 1 by 1 image), or the error. A `Timeout` error means WebKit never delivered the snapshot.
3. Run `await invoke('browser_probe_park', {tabIdx: 0, variant: 'HideOnly', park: false, close: true})`.
Result: HideOnly ______ HideAndResign ______ Detach ______

### Scenario steps: data store (question 3)

D1. Set a cookie.
1. Close any probe child: `await nav({close: true})`.
2. Open a review in the first tab (index 0). Click an empty part of the tab strip, away from the traffic lights (the inspector window is key after step 1, so Cmd+B would go to it, and the first click on the shell only focuses it). The browser starts hidden. Then click the split-pane icon in the view bar whose tooltip reads "Browser split (⌘B)", or press Cmd+B once (a second press goes to fullscreen, a third back to hidden). Click the browser address bar, type `http://localhost:5173/set-cookie`, press Enter. Write down the UUID the page shows under the Document ID.
3. In the same address bar load `http://localhost:5173/read-cookie`. Pass: it shows the same UUID. Every visit to `/set-cookie` sets a new UUID, so the tab must end on `/read-cookie` before you quit, in case the relaunch reloads the tab's last page.
4. Run `(await nav({tabIdx: 0})).state`. Pass: `persistentStore: true` and `defaultStore: true`. Write down `storeIdentity`.
Result: ______

D2. Relaunch.
1. Quit the app with Cmd+Q. Do not stop it with Ctrl-C in the terminal: a killed process may not have written its cookies to disk.
2. Relaunch with `./scripts/tauri-dev.sh`. Open the same review in tab index 0, open its browser, and load `http://localhost:5173/read-cookie` through the address bar.
3. Pass: the page shows the UUID from D1, not `none`.
Result: ______

D3. A second review tab.
1. In a terminal at the repository root, run `git worktree add ../er-proof-wt -b er-proof-wt`. Click an empty part of the tab strip, away from the traffic lights, then press Cmd+O. (Or, if the left panel is not already open, click the icon whose tooltip reads "Toggle left panel [[" at the left end of the tab strip; then click the plus icon whose tooltip reads "Add project" in its Projects header.) A folder dialog opens: choose the `er-proof-wt` folder next to the repository folder. It opens as a second tab at index 1 in the tab strip. In that tab, open its browser (the same "Browser split (⌘B)" icon) and load `http://localhost:5173/read-cookie`.
2. Pass: the page shows the UUID from D1.
3. Paste the console setup again (this is a new launch), then run `[(await nav({tabIdx: 0})).state, (await nav({tabIdx: 1})).state].map((s) => [s.persistentStore, s.defaultStore, s.storeIdentity])`. If it fails with "browser child not found", click tab 0, open its browser, and run the line again. Pass: `true`, `true` and the same `storeIdentity` for both.
4. After the run, remove the extra worktree: `git worktree remove ../er-proof-wt && git branch -D er-proof-wt`.
Result: ______

A scenario that passes only after a timer, a retry or a repeated step is **no**; the scripted pauses above and calling `nav()` or `world()` again to collect events are not retries. A crash or an intermittent failure is **no**. Repeat each passing scenario at least twice before writing **yes**. Do not guess: write **unknown** and say why. Stop and take it to the owner if the observers break Wry IPC, `invoke` or a navigation, if the snapshot holds shell UI or misses the content world's frame, or if the cookie is lost.

Decision:
- Q1 navigation: ______ (yes needs N1 to N7 to pass with a failure signal named in N4; partial when N4 finds none).
- Q2 snapshot: ______ (yes needs P1 and P2 to pass; P3 is recorded, not judged).
- Q3 data store: ______ (yes needs D1 to D3 to pass).

## T16 acceptance

The switch-over run for ER-36: every acceptance row of ER-22 to ER-35, once, end to end.

Environment for the automated rows: Linux (x86_64), headless, at the tip of `agents/br-36` on 2026-12-25. They ran as `cargo test --workspace --exclude er-desktop --exclude er-lint-gate`, `cargo test -p er-desktop`, `cargo test -p er-mcp`, `just clippy`, `bun test` and `bun test browser-tests` (Chromium through Playwright, not WebKit). Linux cannot run the macOS path (WebKit, objc2, the content world, the snapshot), so a row that needs it stays **owner Mac run: pending** even when its logic has a test here. No row is marked passed on macOS.

Mac environment: macOS ______, Mac model ______, display scale ______. Date ______. Back up `~/Library/Application Support/easy-review/v1/` before the run: ER-32's rows import the old notes once.

A row fixed during the run is fixed in its owning task's area as its own commit, and the row is run again.

### ER-22 parking proof

- Debug-only probe, release build unchanged: superseded. ER-29 deleted the probe; run it from `03cc113b6` (see T02). Owner Mac run: pending.
- No comment besides `SAFETY:`, `ErError`, clippy and comment-gate: passed on Linux (automated): `just clippy`, `just comment-gate`.
- `## T02 parking` recorded per variant with a Result: owner Mac run: pending.
- A yes names one variant passing all six scenarios more than once: owner Mac run: pending.
- Owner click-through: owner Mac run: pending.

### ER-23 content world proof

- `install_runtime` and `post_to_runtime` behind a debug command: owner Mac run: pending (macOS-only code; type-checked by CI's macOS job and the stub-cc clippy here).
- Every scenario recorded with a Result: owner Mac run: pending.
- A no says whether "the page sends geometry only" is still safe: owner Mac run: pending.
- Owner click-through: owner Mac run: pending.

### ER-24 host editor surface proof

- `focus_shell` behind a debug command: owner Mac run: pending.
- Scenarios (a) to (f) with a Result: owner Mac run: pending.
- Owner click-through: owner Mac run: pending.

### ER-25 navigation, snapshot and data store proof

- The three questions recorded yes, partial or no: owner Mac run: pending.
- Native functions behind debug commands returning `ErError`: owner Mac run: pending.
- The ADR records what passed and what is unproven: passed on Linux (automated): `just docs-check` over ADR 0148, which names the three mechanisms still pending their Mac run.
- Owner click-through: owner Mac run: pending.

### ER-27 navigation state

- `localhost:5173/x` to `localhost:3000/x` navigates: passed on Linux (automated): `browser_nav_address_table`, `a_navigation_moves_an_existing_child_only_to_another_target`. In the real child: owner Mac run: pending.
- A redirect chain ends on the final URL with loading off: passed on Linux (automated): `browser_nav_a_redirect_chain_ends_on_the_final_url_with_loading_off`. KVO feed: owner Mac run: pending.
- push, replace and hash on `spa.html` move the address without a reload: passed on Linux (automated): `browser_nav_a_same_document_change_moves_the_address_but_not_the_document`. In the real child: owner Mac run: pending.
- Back, Forward, Reload and Stop work and disable when unavailable: owner Mac run: pending (state rules: `browser_nav_a_stop_is_not_a_failure`, `browser_nav_observed_values_become_events`).
- A refused port or a 404 shows a failure with Retry and Open externally: owner Mac run: pending (rule: `browser_nav_a_load_that_finishes_without_a_commit_failed`, `browser_nav_a_failure_then_a_retry`).
- Switching tabs never navigates a page: passed on Linux (automated): `a_tab_switch_shows_its_existing_child_and_never_navigates`, `only_a_navigate_asks_the_webview_to_navigate`.
- `window.open` and `target=_blank` open the default browser once; timer popups open nothing: owner Mac run: pending (rate rule: `browser_nav_popups_open_http_only_and_not_in_a_burst`).
- No automatic proxy fallback; every browser command names its tab: passed on Linux (automated): `a_review_page_has_no_custom_scheme_to_fetch_through`; the proxy and its log group are deleted (ER-36).
- Owner click-through: owner Mac run: pending.

### ER-28 message envelope

- No raw payload; each accepted message names its tab, generation and document: passed on Linux (automated): `an_accepted_message_names_its_tab_generation_and_document`, `a_frame_script_payload_is_not_a_message`.
- Stale, unknown and malformed messages are dropped with a logged reason: passed on Linux (automated): `a_message_from_an_old_document_is_dropped`, `an_unknown_kind_is_dropped`, `hostile_bodies_are_dropped_without_panicking`, `an_oversized_envelope_is_dropped`.
- Two tabs on different fixtures: a hidden tab's load does not change the visible tab: owner Mac run: pending (rule: `a_message_from_a_label_that_is_not_a_current_child_is_dropped`).
- Owner click-through: owner Mac run: pending.

### ER-29 presentation and leases

- Typed text and scroll in `form.html` survive any modal: owner Mac run: pending (owner rules: `a_lease_parks_every_page`, `the_last_release_shows_only_the_selected_tab`).
- Nested modals: the page returns after the last closes: passed on Linux (automated): `a_duplicate_or_unknown_release_is_a_no_op`, `the_last_release_shows_only_the_selected_tab`. Native park: owner Mac run: pending.
- Ten tab switches in 2 s end on the selected page with no focus taken: passed on Linux (automated): `ten_quick_tab_switches_end_with_only_the_selected_page_shown`. Focus in WebKit: owner Mac run: pending.
- Hiding and showing the pane keeps the page; a split drag keeps it on the edge: owner Mac run: pending (rule: `moving_the_pane_moves_only_the_shown_page`).
- The destroy path and the parking probe are deleted: passed on Linux (automated): `git grep -n 'suspend_for_overlay\|reset_all_tab_webviews' crates desktop-ui/src` is empty.
- Windows and Linux build, and the pane says pages are not kept across dialogs: passed on Linux (automated): `cargo test -p er-desktop` on Linux, `without_preserved_pages_a_lease_closes_and_the_release_recreates_the_selected_page`; the notice is `browser-pages-not-preserved` in `BrowserView.svelte`. Windows build: see the ER-36 pull request.
- Owner click-through: owner Mac run: pending.

### ER-30 page runtime

- `__erRuntime` and the `erAnnotation` handler are undefined in the page world on macOS: owner Mac run: pending.
- `hostile.html` gives no selection and no accepted message: passed on Linux (automated): `produces no selection from its synthetic events`, `cannot reach into the overlay` (page world, Chromium). In the content world: owner Mac run: pending.
- A click on text in a link selects the link; a drag on `canvas.html` selects a region: passed on Linux (automated): `selects the link when the click lands on text inside it`, `selects a region when a drag on the canvas passes four pixels`.
- The target shows its outline and a "new" marker until a number arrives: passed on Linux (automated): `draw the saved number, and the selection gives up its new marker for it`.
- A removed overlay host comes back within one frame: passed on Linux (automated): `comes back within one frame when the page removes it`.
- `FRAME_SCRIPT` and `inject_frame_script` are unused; Windows and Linux build and report `annotation_input_isolated: false`: passed on Linux (automated): `git grep -n 'FRAME_SCRIPT\|inject_frame_script' crates` is empty, and the strip says the page can fake a selection there (`says the page can fake a selection where its input is not isolated`).
- Owner click-through: owner Mac run: pending.

### ER-31 host editor and drafts

- A selection opens the strip under the page with the target named: passed on Linux (automated): `opens a draft on a selection, waits for the view, then gives the strip the keyboard`, `draws the draft with its new marker, target, field and three buttons`.
- The page shrinks by the strip's height and the outline follows the reflow: owner Mac run: pending.
- A missing or ambiguous target says "Target no longer on page": passed on Linux (automated): `says the target is gone when the page reports the draft's selection missing or ambiguous`.
- After a page click, typing reaches the strip and `hostile.html` records no key: owner Mac run: pending (focus hand-off is WebKit's).
- Space types a space in the note; held Space uses the page only while it has focus: passed on Linux (automated) for the page side: `hands the page back while Space is held`. The note field with WebKit focus: owner Mac run: pending.
- Escape collapses the strip and keeps the draft: passed on Linux (automated): `collapses on one Escape in the note field and stays in annotate mode`, `steps back on Escape: the replace prompt, then the strip, then annotate mode, keeping the draft`.
- A new selection asks "Replace target?" and never swaps on its own: passed on Linux (automated): `asks before a new selection replaces the open draft, and never swaps on its own`.
- Drafts and their text survive modals, pane hide and show, and tab switches: passed on Linux (automated) for the text: `keeps each tab's text apart, outside any component`. With parked pages: owner Mac run: pending.
- Save goes through `er_send`; a retry never duplicates: passed on Linux (automated): `a_draft_is_published_in_the_view_and_saved_once_as_a_numbered_browser_annotation`, `treats a save whose reply was lost as saved once its row is stored`.
- A save after the tab moved to another view is refused and keeps the draft: passed on Linux (automated): `a_save_after_the_tab_moved_to_another_view_is_refused_and_keeps_the_draft`.
- Saved notes are listed in Comments; selecting one scrolls the page to its marker: passed on Linux (automated) for the page side: `brings the marker's target into view, only for its own document and a known note`. In the app: owner Mac run: pending.
- The in-page composer is gone: passed on Linux (automated): `git grep -n 'LegacyComposerSubmit\|onComposerSubmit\|openPageComposer\|__er_composer_submit' crates desktop-ui/src` is empty.
- `hostile.html` cannot cause a save: passed on Linux (automated): `a_page_cannot_save_a_note_through_the_retired_composer_submit`.
- The owner accepts the docked strip and clicks through it: the docked strip was accepted in the ER-31 review ("Docked strip is fine"), to confirm at the Mac run; the click-through is owner Mac run: pending.

### ER-32 storage v2

- The kind is registered and enveloped, and the lint gates pass: passed on Linux (automated): `the_kind_is_registered_once_and_its_assets_are_ignored`, `just clippy`.
- A missing file reads empty; a damaged or newer file is an error in Comments and no write replaces it: passed on Linux (automated): `a_missing_file_reads_empty_and_writes_nothing`, `a_damaged_file_is_an_error_and_refuses_every_write`, `a_newer_version_is_refused`.
- Numbers are assigned on first save, rise, and are never reused: passed on Linux (automated): `concurrent_adds_each_get_their_own_number`, `delete_and_clear_remove_rows_and_their_assets`.
- An add with a stored `client_id` returns the stored row: passed on Linux (automated): `an_add_writes_the_asset_and_the_record_and_a_retry_returns_the_stored_row`.
- Assets live under `browser-assets/` and are read by id only: passed on Linux (automated): `an_asset_is_read_by_id_and_checked_again`, `an_asset_directory_that_is_a_link_is_refused`.
- `ui-annotations.json` imports once with its screenshots and stays untouched: passed on Linux (automated): `a_v1_file_imports_once_with_its_screenshots_and_stays_on_disk`, `a_damaged_v1_file_blocks_the_load_and_writes_nothing`. A read that must not write imports nothing: `v1_rows_read_through_the_legacy_mapping_with_no_image`.
- The ADR records the kind, the import and the refusal; docs-check passes: passed on Linux (automated): ADR 0150, `just docs-check`.
- The owner opened the app on their own data and saw the old notes imported: owner Mac run: pending.

### ER-33 screenshots

- A preview appears within 2 s; Remove image and Recapture work; the save keeps the image: passed on Linux (automated) for the flow: `shows a preview with Remove image and Recapture, and only Recapture without one`, `a_held_image_is_previewed_from_the_host_and_saved_with_its_note`. The 2 s and the real snapshot: owner Mac run: pending.
- The image shows the outlined target and its number, never the hover box, cursor or other markers: passed on Linux (automated) for the page side: `hides the hover box, the cursor and every other marker, then replies with the page's geometry`. The snapshot: owner Mac run: pending.
- At Retina and 125 % zoom the outline lines up within 2 px: owner Mac run: pending.
- Navigating, scrolling, resizing or zooming during capture discards the image: passed on Linux (automated): `a_scroll_during_the_snapshot_gives_no_image`, `a_new_document_during_the_snapshot_gives_no_image`, `bumps geometry_rev when the page scrolls during a capture`. Two same-rect regions at different scrolls are not swapped: `tells two regions with the same rect apart by the scroll they were drawn at`.
- A saved note's image is `Captured` with its PNG under `browser-assets/`: passed on Linux (automated): `a_held_image_is_previewed_from_the_host_and_saved_with_its_note`. A picture whose number another save took is dropped under the lock: `a_picture_drawn_with_a_number_another_save_took_is_dropped_under_the_lock`.
- No `getDisplayMedia`; one `image` crate in `Cargo.lock`: passed on Linux (automated): `git grep -n getDisplayMedia desktop-ui/src crates` finds no use, `grep -c 'name = "image"' Cargo.lock` prints 1.
- Owner click-through: owner Mac run: pending.

### ER-34 prompt format

- The renderer is pure and matches the fixtures byte for byte: passed on Linux (automated): `element_with_image_matches_prompt_and_caption`, `just clippy` (`er::core_io`).
- Copy and export use it, with stored numbers: passed on Linux (automated): `headings_and_images_use_stored_numbers_not_list_position`, `renders_browser_comments_and_drops_missing_ones_when_only_unresolved`. Send to agent is gone in 1.0.
- Page text cannot start a section or fake a tag: passed on Linux (automated): `hostile_page_values_stay_on_one_escaped_line`.
- Copy mentions er-mcp when images exist: passed on Linux (automated): `cargo test -p er-core browser_prompt`.

### ER-35 er-mcp tool

- The tool is registered, read-only and served by `headless`: passed on Linux (automated): `browser_annotations_tool_is_read_only_and_advertises_its_arguments`.
- Blocks come in order; images are `image/png`, capped at 16 MiB: passed on Linux (automated): `browser_annotations_come_as_prompt_caption_image_then_records`, `images_past_sixteen_mib_on_the_wire_are_named_and_omitted`.
- No absolute path; a load error is a tool error: passed on Linux (automated): `a_symlinked_root_and_assets_dir_show_no_path_in_any_block`, `a_malformed_browser_file_is_a_tool_error`.
- Desktop and MCP read the same rows for the same PR: passed on Linux (automated): `a_pr_tab_and_mcp_read_the_same_rows`.

Result: pending the owner's Mac run.

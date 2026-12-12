# Stories stand in for the backend and mirror the app's layout boxes

_Area: front-ends._

Storybook renders desktop components with no Tauri window and no backend, and outside the containers the app mounts them in. A component that calls `invoke` or `listen` on mount throws there, and one that relies on `sticky`, `absolute` or flex sizing renders wrongly without its real parent. So the harnesses and playgrounds under `desktop-ui/src/lib/stories/` pre-seed state, replace backend-bound children, and rebuild the parent box — and the order and shape of that set-up is load-bearing.

## Choices that would surprise a reader

- **The arena launcher harness installs its mocked Tauri internals before the launcher mounts.** The launcher's effect asks for providers on its first run, so mocks installed later miss that call.
- **The view-bar harness claims the pending-review key before the bar mounts.** Holding the key makes the bar's `follow` a no-op, so it does not try to read the review from a backend that is not there.
- **The main-layout playground renders a visual stand-in for the terminal by default.** The real terminal component calls `invoke` and `listen` on mount, which throw in Storybook; turning `mockTerminal` off needs a real Tauri window. The playground's right-rail callbacks are deliberate no-ops, because the rail's state is driven by Storybook args.
- **The diff-composer harness wraps the composer in a box that mirrors the diff view's scroll container.** The composer's `sticky` placement docks to that box and its `absolute` placement resolves against it; filler rows stand in for code.
- **The tour-rail harness mounts the rail inside a definite-height flex row, as the diff view's tour split does.** Without that row the ruler's strip drops below the rail and collapses to its content height.
- **The tab-strip "new changes" story seeds a baseline with `tabSeen.markSeen(idx, "v0")` and gives those tabs `change_token: "v1"`.** `hasUnseen` returns false for a tab never passed to `markSeen`, so the dot lights only when a recorded baseline differs from the current token; active tabs, tabs whose token matches the baseline, and tabs with no token and no baseline stay dark.

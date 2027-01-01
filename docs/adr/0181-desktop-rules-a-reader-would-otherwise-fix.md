# Desktop rules a reader would otherwise "fix"

_Area: front-ends._

The desktop crate and the page's stores carried these reasons as comments (ADR 0076). Each is a rule a competent reader would get wrong without it. Rules that belong to a decision recorded elsewhere went there: thread naming to ADR 0163, editing a posted GitHub comment to ADR 0053, and the lazy-hunk retry to ADR 0129.

## The desktop crate

- **The PR-open freshness key agrees field for field across its builders.** The sidebar hint, an open with no hint and the key built after a sync must produce the same key. If they differ, every open after a sync is a cache miss, which is safe, and the stale pill lights on a clean reopen, which is wrong. The key built after a sync pins the head the cached diff was computed against, falling back to the PR's head, so the pill stays dark until the head moves again.
- **A branch tab finds its PR by head branch, in its own repository, preferring an open PR.** A tab that names a repository looks only in that repository's PR list, because a branch name can exist in several repositories and would otherwise match a PR in the wrong one. Among PRs on that head, an open one wins over a closed or merged one.
- **The browser state restores from the keys an older tabs record used.** A saved URL and layout are read back under their saved names after view state moved out of the tab state (ADR 0068). Dropping those names loses them for anyone who has not saved since.
- **Dev-server detection tries an explicit port first, then specific commands before general ones.** A `--port` or `-p` in the dev or start script wins. Otherwise a framework's own command is matched before the bare `vite` match, and a `package.json` with no signal falls back to Vite's default.
- **Dev-server detection reads `package.json`, then a Python project's pyproject manifest, then `Cargo.toml`, at the repository root.** The first one that names a server wins. A Python or Rust manifest names one only through a dependency whose server has a fixed default port (Django, FastAPI, Uvicorn, Flask, Streamlit and Gradio; Leptos, Loco and Rocket, and Yew, Dioxus or Sycamore served by `trunk` or `dx serve`). The dependencies are checked in a fixed order and the first match wins, so a Flask app that also depends on Uvicorn gets Uvicorn's port; a Cargo dependency renamed with `package =` is not seen. A manifest that is a link, not a regular file, too large, or unreadable names nothing and the next one is read, because a pull request can plant any of these and the check runs on the desktop's main thread. A manifest with no such dependency names nothing, unlike `package.json`, because a Python or Rust project is often not a web app at all, and a guessed port would point the browser at nothing.
- **A run is routed to the actor that holds it, not to the active tab's.** An arena or flow run keeps going on the workspace actor that started it after the page moves to a tab of another project, and tabs of different projects map to different actors. So a run read, a control or an acceptance looks for the actor whose view holds the run id or the run's `.er` directory, and falls back to the named or active tab's actor only when none does. Routing by the active tab would read or command the wrong actor, and the run would look lost.
- **Startup uses the active project only while its folder exists.** With no repository in the working directory, the launch root is the active project's folder if it is still on disk, otherwise the first saved project that is. A project that was moved or deleted would otherwise stop startup before any window appears.
- **The tab warmer stays inside the active repository and yields to the page.** It warms only the tabs on the active tab's repository root, so another project's tabs are never loaded unasked. It loads them one at a time with a pause between loads and skips any tab that became active or was closed meanwhile, so the page's own fetches go first.

## Rules the page repeats from Rust

A value the page can derive is left out of a resource (ADR 0072), so a few rules exist on both sides. No shared fixture ties the two copies together, so a change to one of these rules in Rust needs the same change in `desktop-ui/src/lib/stores/`.

- **The PR whose status a tab's card shows** is picked as the desktop's GitHub status key picks it. A remote PR tab names its PR. A local tab with a PR number keeps the number and finds its repository in the held PR lists. A branch tab takes the PR whose head is the viewed branch, an open one first.
- **The PR detected for a branch** is the tab's own PR when it has one, and none on a remote PR tab. Otherwise it is the first open PR whose head is the viewed branch, or else the first one on that head in any state.
- **The current worktree** is the one at the root the tab shows.
- **The PR list cache is keyed by the project's remote string exactly,** never normalised, so the page and the backend name the same list.
- **A PR list's age is computed on the page,** so the resource's version does not move as time passes.
- **The trunk branch names** that are never a stack layer match the list in the GitHub stack code (ADR 0180).
- **A browser annotation saved before page keys held the origin or a hash route** still matches its page by path, or by its old hash-route key.

## Consequences

These rules have tests where a test can see them. The page-side copies are tested on the page and the Rust ones in Rust, so the two can drift apart without a failing test.

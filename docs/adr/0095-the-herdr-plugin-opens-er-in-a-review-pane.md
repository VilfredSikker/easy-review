# The Herdr plugin opens er in a Review pane

_Area: tooling._

`tools/herdr-easy-review` runs the TUI inside Herdr. Herdr starts a plugin's
pane command in the plugin directory, not in the workspace, and an action is
not a pane process, so every path that opens Easy Review goes through one pane
entrypoint, `open.sh`, which finds the checkout and moves there itself.

## Choices that would surprise a reader

- **`open.sh` changes to the workspace checkout before it runs `er`.** Herdr
  starts the pane in the plugin directory so the manifest's relative
  `bash open.sh` resolves; without the change of directory, `er` reviews the
  plugin's own repository.
- **The checkout is `worktree.checkout_path`, then `workspace_cwd`, then
  `focused_pane_cwd`.** The checkout path is the workspace's identity and stays
  the same when a Review tab is the focused pane.
- **The pane is never opened with `--cwd`.** Herdr would start the pane command
  there, and the manifest's relative `bash open.sh` would not resolve.
- **The pane is renamed to "Review" after it opens.** Herdr lowercases the
  title given in the manifest.
- **A clicked PR link opens a Review pane instead of running `er` from the
  action.** An action is not a pane process, so `open-pr.sh` opens the pane
  with `--env HERDR_PLUGIN_CLICKED_URL=<url>` and `open.sh` runs
  `er --remote <url>`. The variable has to go through `--env` because Herdr does
  not treat it as a managed override.
- **An event-hook open does not take focus; a manual one does.** An automatic
  open on `worktree.created` must not pull the user away from the worktree pane
  they are in.
- **The scripts read JSON with a `sed` helper, not `jq` or Python.** Herdr's
  payloads are small single-line objects and only a few string fields are
  read, so the plugin takes no extra dependency.
- **Every command in the manifest names its script relative to the plugin directory.** The pane, the `worktree.created` hook and both actions run `bash <script>.sh`, not a script at an install path resolved at run time, so they rely on Herdr starting plugin commands in the plugin directory, as it does a pane's. Moving a script inside the plugin means updating the manifest, and a Herdr release that changed that working directory would break every command at once.
- **The scripts are tested under macOS's `/bin/bash` 3.2 as well as Linux's bash 5.** The manifest runs `bash` from the user's `PATH`, which on a stock Mac is 3.2, and 3.2 fails under `set -u` on an empty array that bash 5 accepts. CI's `herdr-plugin` job runs the tests on `macos-latest` with `HERDR_TEST_BASH=/bin/bash`, and a test fails if that run gets any other major version.

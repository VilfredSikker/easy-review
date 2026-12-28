# CI runs only the touched jobs on a pull request and every job on a push to an integration branch

_Area: tooling._

Agent sessions push to a pull request many times an hour, and the full CI matrix (Linux tests, clippy, a Windows build, a macOS desktop check, the desktop UI gate and browser tests, er Map, the PR bot, the release scripts) costs far more than most pushes need. What a push may skip, and what still has to run, is set in `.github/workflows/ci.yml` and the `tauri-linux-deps` composite action.

## Decision

- **A pull request runs only the jobs whose inputs it touched.** The `changes` job lists the PR's files with a path filter, and each job waits on its area's output. A change to the CI workflow or to `.github/actions` starts every job.
- **A push to `main`, `staging` or a release branch runs every job.** A filter that missed a dependency then fails on the integration branch instead of hiding. Until 1.0.0 everything lands on `staging` (ADR 0103), so `staging` is on the push list.
- **The docs check runs on every pull request, unfiltered.** A code rename breaks a citation as surely as a doc edit does.
- **A pull request shares one concurrency group, and each push has its own.** A new push to a PR cancels the run it replaced. A shared group on `main` would drop queued full runs when merges land close together.
- **Jobs read only.** The workflow gives every job `contents: read`; the `changes` job adds `pull-requests: read` so the filter can list a PR's files.
- **Third-party actions are pinned to a commit,** with the tag as a trailing note, in every workflow and composite action. A retagged action would otherwise run on `main` with the repository token and could write the caches later runs restore. `scripts/release-tests.sh` fails on an unpinned action.
- **Some jobs guard a build graph, not a test.** `headless` checks er-service with no Tauri system libraries, and `check-desktop` checks er-desktop and er-tui each in its own graph. Resolver 2 unifies er-service's features across a workspace build, so only these fail when a front end relies on a feature, such as `watch`, that another crate turns on. `just build-service-headless` and `just check-desktop` run the same checks locally.
- **The Windows job proves only that the service and the TUI build,** and that a command is found the way Windows finds it. Windows ships no package yet.
- **The test job fails if the tests leave the tree dirty.** A stray generated export lands in an untracked directory that no diff of the committed generated TypeScript would see.
- **The Tauri system libraries come from the Actions cache.** A plain `apt-get install` in every job was slow and stalled on a slow mirror. The cache action skips `apt-get update`, so the composite action runs it first: with stale package lists the install fails on files the mirror no longer has, and the cache action still succeeds and caches nothing. The cache key is the package list and the runner image (`ImageOS` and `ImageVersion`, passed as the cache's `version`), not a hand-bumped number: a new image can drop a library the cached packages need, and a cache that saved nothing then lasts only until the next image. The action checks with `pkg-config` that the libraries are there and, if not, installs the same package list with `apt-get`, so an empty cache costs a slow job, not a broken one. The step has a short timeout, since a stalled mirror should fail fast and a re-run usually gets a good one. On a cold cache the step runs `apt-get update`, the cache action's install and, if that saved nothing, a second install, all inside that limit, so a timeout there means a re-run, not a fault.
- **The ESLint cache key includes the config and the custom rules,** because ESLint keys a cached result on the file and the config, not on a custom rule's code.

The clippy gate's stale check stays local, and CI runs the whole desktop UI gate; both are ADR 0038's.

## Consequences

- A cross-area break that a filter misses lands on `staging` and fails its push run, not the PR.
- A new workflow or composite action must pin its actions, or the release tests fail.
- Each runner image rotation starts a cold apt cache, and the first job on it pays for the install.
- The composite action lists only the packages the runner image lacks, so a runner image that drops one breaks every Linux job that builds the desktop until it is added.

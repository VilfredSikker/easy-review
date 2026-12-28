# A project is its repository root, and its remote comes from local git config before gh

_Area: git-github._

## Context

Projects are registered from the folder picker, from every PR or branch open, and from MCP pins. Each needs the GitHub `owner/repo` its PRs and inbox items are keyed under. `gh repo view` answers that, but it costs a process start and a network round trip, and the sidebar's worktree refresh asks for the remote of every repository it lists.

## Decision

- **A project row is keyed by the repository root,** never the path it was registered from. `git remote` resolves from anywhere inside a repo, so a row named after a subdirectory would take the real repo's remote and collect its PRs under an id nothing else resolves.
- **The sidebar reads the remote from local git config first.** It reads `git config --local --get-regexp` for the remote URLs and prefers `origin`, then `upstream`, the order `gh` uses. Only a github.com URL that parses as an `owner/repo` slug counts; anything else, including a local-path origin, falls back to `gh`, which reaches GitHub. A repository with no usable remote gets no slug.
- **Registration only backfills a missing remote.** It runs on every open, so for a project already registered with a remote it skips both the `gh` lookup and the write.
- **An inbox item opens in the project it was filed under while that project exists,** then in the project with its repo root, then in the project with its remote slug. Items filed against a deleted project or an old subdirectory row still open.
- **An empty reorder changes nothing,** so a bad client cannot wipe the project list.

## Consequences

- A repository with no GitHub remote, or a non-GitHub host, pays the `gh` call each time its remote is asked for and still gets no slug.
- A remote set only in global or system git config is not read locally; `gh` answers for it.

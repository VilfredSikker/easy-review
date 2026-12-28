# A PR stack comes from gh stack in a checkout and is rebuilt from the open PR chain elsewhere

_Area: git-github._

## Context

A stack is an ordered chain of branches on a trunk. Each layer carries one PR based on the layer below, so a reviewer sees only that layer's diff. er shows the stack of the viewed branch as rows: the top of the stack (the newest PR, which merges last) first, and the trunk last as a row that cannot be opened. The `gh stack` extension knows a stack exactly, but only in a checkout. A remote PR, or a PR whose head is not checked out, has no checkout to ask. Asking at all costs a subprocess per branch, and most PRs are not stacked.

## Decision

- **In a checkout, `gh stack view --json` is the source.** The extension owns membership, order and each layer's state. It lists branches trunk first, so er reverses them. Unknown fields are ignored, so a newer extension can add some without breaking the parse. The trunk is added as the last row only when the extension did not list it as a layer. A layer reads as merged or queued when its own flag says so, as `gh stack` shows it, or when its PR state does.
- **Without a checkout, the chain is rebuilt from the repository's open PRs.** A PR whose base is another PR's head sits directly above it. Where several PRs are based on one layer, the oldest continues the chain. A PR whose head is a trunk name (`main`, `master`, `develop`, `dev`) is never a layer, or every PR based on `main` would chain to a main-to-production release PR. A chain of one PR is not a stack.
- **A lookup has three outcomes (ADR 0077).** A branch outside any stack and a missing extension are steady states, recognised by the extension's own wording ("is not part of a stack", its `gh extension install` hint), and read as unavailable. Anything else (no `gh`, auth, network, output that does not parse) is a failure. It renders the same, but it is marked retryable. The install hint becomes a short "not installed" line, and other reasons are cut to one line for the row. The call runs with prompts disabled, like every `gh` call (ADR 0093).
- **The desktop shows the control only where a stack is likely or a lookup failed.** Before a lookup has answered, the control shows only as a placeholder, and only where the held PR lists make the branch look stacked: an open PR is based on it, or its own PR is based on another open PR's head. A definitive "not in a stack" or a missing extension hides the control. A failed lookup keeps it, so the reason and the refresh stay reachable.
- **The badge counts layers only.** The page adds the trunk row after the layers, and only when the payload did not list it, so `position / size` reads as the layer's place in the stack. A row can be switched to only when it has a PR to open and is not the layer on screen.
- **The trunk names are written twice and must agree.** `TRUNK_BRANCHES` in `crates/er-github/src/gh_stack.rs` decides the rebuilt chain, and the copy in `desktop-ui/src/lib/stores/prAdapter.ts` decides whether the page expects a stack. No test ties the two together.

## Consequences

- A rebuilt chain sees only open PRs. Merged lower layers are missing and flags such as needs-rebase are unknown, so a stack whose lower layers have merged looks shorter from a remote PR than from its checkout.
- A stacked PR that the page does not judge likely shows no control until a lookup runs for another reason.
- A branch on a trunk with another name (`trunk`, `release`) can be taken for a layer. Adding a name means changing both lists.

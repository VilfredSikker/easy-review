# Reviewing a pull request never checks out the user's working tree

_Area: git-github._

Opening a PR fetches its head and base refs and diffs them where they lie. The working tree is untouched, in the TUI (`--pr`, PR URLs) and in the desktop alike, and `DiffMode::PrDiff` is a view over refs rather than over the checked-out branch. Checkout-based flows exist, but only when the user asks for one; nothing a review opens may move the user's HEAD on its own.

A review tool that mutates the tree it is reviewing breaks in ways that surface late. A checkout moves the user's branch, can lose uncommitted work, and — the quiet one — swaps the diff underneath the annotations being written against it. Comments, findings, and tours are anchored by file and line; if opening a PR rewrites the working tree, those anchors describe content that is no longer on screen, and the staleness that results looks like a bug in staleness detection rather than in the checkout.

## Consequences

- The local branch and the PR head are two real diffs, not one diff with a source flag, so they stay two view buckets (`Branch` vs `PrDiff`) with separate sidecars. Collapsing them would have to answer which tree a line anchor belongs to.
- A new PR entry point added to either front end must reuse the ref-reading path. Reaching for `gh pr checkout` (or any `git checkout`) to "get the files" reintroduces the mutation this decision exists to prevent.
- **A checked-out branch reads the working tree.** `fetch_pr_diff` returns nothing for the Branch, Unstaged and Staged views of a tab with a checkout, so they show live edits; PrDiff and Tour still use `gh pr diff`, because PrDiff is the head-versus-base parity view by design. A remote-only tab reads the remote diff; a local PR tab has a clone and reads the local one, otherwise Branch and PR Diff would load the same network diff.
- **A preview head is kept only if it held still.** The head is read on both sides of the diff fetch and dropped when it moved, so a preview never reads files at a commit the diff was not taken from.
- **A preview reads each side from where the view can reach it.** An added or deleted file is rebuilt from its diff section, except a binary image, whose section has no lines to rebuild from. On a local review a deleted file is read from its old blob, because the PR head's parent need not hold a file the PR deleted. A modified image's earlier side is also read from the old blob, which a remote review cannot reach, so it shows no earlier side there.
- **A PR refresh reads base and commits in one lookup.** The head fetch and `gh pr view` overlap; the base fetch follows. When the union fails, the two-call form keeps its error split: a base failure is fatal, a commit failure leaves the existing list.
- **A lazy diff is a byte count.** A raw diff over 200,000 bytes is parsed by header, with small files parsed eagerly; a byte count is O(1) where counting lines is O(n). A lazy stub is never a missing file: comment relocation and finding staleness skip it, and a remote tab has no git fallback to parse it.
- **Reviewed marks.** A mark with no stored hash is a legacy mark and stays; a mark whose path left the diff is an orphan and a full refresh drops it. A quick refresh hashes with the fast hash and skips SHA-256.

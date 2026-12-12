# A failed GitHub or git probe is never read as an answer

_Area: git-github._

Many `gh` and `git` calls are probes whose negative answer triggers something: "the branch is gone" offers Restore, "no pull request" changes what the tab offers, "no unresolved threads" claims the feedback is addressed. A probe that could not run (`gh` not installed, a timeout, a spawn failure, no network) says nothing about the question, so it must not take the negative answer's place. Where the probe only decorates a view, the failure degrades to the value that claims nothing; where the answer drives an action, it surfaces as an error.

## Choices that would surprise a reader

- Whether a remote branch still exists returns `Err` when GitHub could not answer, never `false`: a network failure read as "deleted" would offer Restore for a branch that is still there.
- During a branch delete, a tip lookup that finds nothing is left to the `DELETE` call rather than read as "already gone", because a 404 there can also mean the viewer has no access, and that must surface as a failure.
- Only `gh`'s explicit "no pull requests found" counts as a branch with no PR; an offline, unauthenticated or timed-out `gh` is a probe failure.
- Review-thread lookups distinguish a `gh` that could not run (`NotInstalled`, `Timeout`, a spawn failure) from a `gh` that answered with a non-zero exit. The first is an error; only the second falls back to treating every thread as unresolved, or to the default addressing summary.
- Thread-addressing pagination is capped, and a result cut off at the cap forces "all addressed" to false, since more threads may exist past it.
- A parse error in one chunk of `gh api --paginate` output fails the whole read instead of skipping the chunk; a partial list would look complete to a caller reconciling a retry.
- `gh pr checks` with no checks configured is an empty list, but a `gh` that could not run is an error, not "no checks".
- A PR whose branch has no upstream may fall back to a local-only diff, and a stacked PR whose base branch is missing on origin may fall back to the base commit GitHub recorded. Only those two named failures fall back (`crates/er-github/src/checkout.rs`); any other fetch failure, a network error included, fails rather than showing stale state.
- A repository with no `origin` remote skips the check that a PR belongs to it: there is nothing to compare against, so `gh` is left to decide.
- A failed current-login lookup does not fail the review-queue listing; it only loses the "review requested of me" decoration.
- On the git side, decorations degrade to the empty claim: a commit is marked unpushed only when git positively says so (any failure yields no marks), a failed `git check-ignore` yields "nothing ignored", and a batch diffstat skips a commit missing from the object database instead of failing the batch.

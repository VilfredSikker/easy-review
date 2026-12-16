# An idle tab reads its pending review once, and the host answers a repeat read

_Area: git-github._

_Amends ADRs 0121 and 0122._

The desktop, idle on one PR tab, read the viewer's pending review from GitHub about eleven times a second, which spends the hourly GraphQL budget in about 25 minutes. The loop was in the effect that shows the active PR's status. It read the whole page view, and the page view carries that status. So each status that arrived re-ran the effect, and the re-run released the status, which drops the held value, and showed it again, which fetches it. Each drop took the GitHub record off the page, so the pending review's key fell from `owner/repo#N` to `#N` and back, and each fall started a new read.

The status is now shown from the PR it names (`desktop-ui/src/lib/stores/prStatusShown.svelte.ts`), so a status that arrives does not show itself again. The pending review follows the key and the tab only, not its own state, and a key that loses its repo on the same tab keeps the review it has. A key that gains its repo keeps it only when that repo is the one the tab last named, and a review whose PR number is not the key's is dropped. `desktop-ui/src/lib/stores/pendingReviewIdle.svelte.test.ts` holds an idle tab to one status read and one review read.

## The host answers a repeat read

The page's fix stops this loop; the host now stops the next one too. `crates/er-desktop/src/resources/pending_reviews.rs` keeps the last answer per tab. A read on that tab within 15 seconds, for the same PR, checkout, branch and head, gets that answer without a call to GitHub. A new head, a different PR, or a branch switch on a working tab reads again. A read that started before a write and lands after it does not replace the write's read-back. An answer older than the window is dropped when the next one is held, so closed tabs do not pile up.

- **A write leaves its own read-back.** Adding or removing a comment already reads the review back on the user handle, so that answer becomes the held one, and the page's read after the write costs nothing. Submitting a review, posting a comment and submitting a decision drop what is held for that PR. Any of these writes that fails drops the tab's entry, since it may have changed GitHub before it failed.
- **A read that GitHub answers goes on the background handle.** That read is the page's own, and it is what looped. On the background handle, ADR 0122's gate and cap hold it, so a loop that gets past the 15 seconds is capped and logged. Writes and their read-backs stay on the user handle.
- **Opening the Review popover is a background read too.** The read protocol does not say whether a click or an effect asked. Telling them apart, or letting a click force a fresh read, needs a field on the `pending_review` key, which is a protocol change, so it is not built. A click therefore sees an answer up to 15 seconds old, unless a write on that PR came first. Under a rate-limit hold it gets the held answer or the hold's error. That is no worse than GitHub's own refusal.
- **Only answers are held.** A failed read is not held, so the next fetch tries again, and the background cap bounds those retries.

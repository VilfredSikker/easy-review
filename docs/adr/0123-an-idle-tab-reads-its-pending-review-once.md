# An idle tab reads its pending review once

_Area: front-ends._

The desktop, idle on one PR tab, read the viewer's pending review from GitHub about eleven times a second, which spends the hourly GraphQL budget in about 25 minutes. The loop was in the effect that shows the active PR's status. It read the whole page view, and the page view carries that status. So each status that arrived re-ran the effect, and the re-run released the status, which drops the held value, and showed it again, which fetches it. Each drop took the GitHub record off the page, so the pending review's key fell from `owner/repo#N` to `#N` and back, and each fall started a new read.

The status is now shown from the PR it names (`desktop-ui/src/lib/stores/prStatusShown.svelte.ts`), so a status that arrives does not show itself again. The pending review follows the key and the tab only, not its own state, and a key that loses its repo on the same tab keeps the review it has, as a key that gains it already did. `desktop-ui/src/lib/stores/pendingReviewIdle.svelte.test.ts` holds an idle tab to one status read and one review read.

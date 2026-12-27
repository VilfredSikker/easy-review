# Three wire additions let a front end retry a PR comment, show an unread check list, and know a cost refusal by kind

_Area: desktop-protocol._

_Amends ADR 0080._

Three places on the wire made a front end guess. The desktop's PR-level comment carried no client id, so each retry of a failed post reached the service as a new comment. A failed `gh pr checks` read became an empty check list, which looks the same as a pull request with no checks. And the Arena's over-limit refusal reached the page as a plain refusal that the launcher and the arena store told apart by its text. The owner chose to add one field or kind for each (2026-12-27). Each addition is additive: an older reader ignores the new field, and no stored format changes.

## Decision

- **`post_github_pr_comment` carries `clientId`, and the overview's composer keeps one id per draft.** It is `string | null`, like the other comment writes, and the desktop passes it to the service unchanged. The service already holds an unknown outcome under the client id and reconciles before it posts again (ADR 0053), so a retry of the same draft adopts the earlier post rather than adding a second public comment. The composer takes a new id only after a post lands. A draft edited after a failure keeps its id, so an earlier post that did reach GitHub wins over the edit.
- **`PrOverviewData` carries `checks_error`, and the PR card on the wire carries it on to both front ends.** The read sets it when `gh pr checks` could not run or answered something other than JSON. The failures that count are the ones the remote check read already treats as failures: gh missing, a timeout, a rate limit, a process that did not start. Any other refusal still means no checks, because gh refuses a branch with no checks reported. The desktop shows the error as a notice in the overview's Checks section, and the TUI shows it in the PR overview panel. The field is left out of the serialized record when empty, so cached overviews read as before.
- **The Arena's cost refusal has its own error kind, `cost_limit`.** The engine returns it as a typed error, the service keeps the type through to the wire, and the launcher and the arena store match on the kind. The message keeps the engine's wording, and nothing matches on it any more. The launcher shows its own approval prompt for this kind, so a person sees no change.

## Consequences

- An adopted edit is discarded without a word, unlike in ADR 0053's composer. When a retry adopts an earlier post, the service answers as it does for a new post, and the overview's composer clears its text and its id on any success. ADR 0053 keeps an adopted edit in the composer and says it was not posted; this composer cannot, because the answer does not say the post was adopted. Telling the two apart needs the answer to report an adoption, which is a follow-up.
- A whole failed overview read is still only logged. With no overview there is no `PrOverviewData` to carry the error, so showing it would need a field on the tab's PR resource. That is a separate change to the wire.
- The desktop's own check list comes from the `pr_status` resource, which reads checks separately, keeps polling, and still turns a failed read into an empty list. The overview is read once and reused until a forced reload, so its error can outlive the failure. The notice therefore shows only while the polled list is empty: a list that has since loaded wins over a stale error.
- A remote PR's overview never reads checks, so its card never carries a `checks_error`.
- A new `ErErrorKind` must be added to the front end's list of known kinds. Otherwise `asErError` reads it as `internal`, and a kind-based match silently stops matching.

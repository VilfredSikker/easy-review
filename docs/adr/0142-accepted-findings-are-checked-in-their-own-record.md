# Accepted findings are checked in their own record

_Area: findings._

_Amends ADRs 0059 and 0065._

ADR 0141 lets accepted findings outlive the head they were raised on, so Validate has to say which still hold. `validation.json` cannot carry that: it belongs to one general review, and the next full review replaces both. The results are in `accepted-validation.json`, which only er writes. The agent drafts outcomes in its staging directory, and the job commit merges them into the stored record.

- **An outcome is keyed by the finding's id and its acceptance time.** The same finding accepted again starts unchecked.
- **The accepted row is never rewritten.** Its stored line and title are the keys dispositions and dedup use (ADRs 0105 and 0114), so a moved finding keeps them, and the outcome holds the text of the new place. That text is read by er from the diff at the line the agent names. An agent's own quote of the code is ignored, and a line outside the diff is counted as not placed. er keeps the line number too, because the same text can stand on several lines.
- **A resolved outcome hides the row whatever an arbiter ruled.** The check read newer code than the ruling did. It stays hidden on later heads: Validate looks only at active findings, so a concern that comes back is found by the next review, not by Validate. That keeps each Validate from paying again for everything already fixed.
- **A later check adds to an earlier one.** The agent is told to send only what changed, so a field it leaves out keeps the earlier correction. A row with no stored line text keeps its earlier-review mark even after a check, because er has nothing to place it by.
- **Otherwise the newer of the check and an arbiter's ruling sets the confidence.** Both are opinions on the same row, and only their dates say which one saw more. The ruling's own date counts, not the file's, because a changes-only round carries old rulings into a new file.
- **Validate takes only active accepted findings that are from an earlier head or have lost their place, and were not checked on this diff already.** Checking rows raised on this head would pay for an answer er already has.
- **A run records the whole view's diff beside its own when it read less.** Ignored files and a file selection narrow the diff a run reads, so its hash never equals the view's. A row counts as raised on this head when either hash matches. Runs from before this record have only their own hash, so their rows are checked once.
- **A check on a later head does not change an older round.** Accepting another finding rebuilds the round its run started in, and that round is about the code the run read.
- **It is a job of its own**, beside the ones for the review and for GitHub comments, so a bucket with accepted findings and no general review can be validated. It carries its own copy of the current diff, because the bucket's copy is the one the review was made on, and checking expert findings needs that one.

## Considered Options

- **Write the outcomes into `accepted-findings.json`.** Rejected: that file records what the person accepted, and an agent's later opinion would be mixed into it.
- **Extend `validation.json`.** Rejected: a full review clears it, and with it every accepted finding's answer.

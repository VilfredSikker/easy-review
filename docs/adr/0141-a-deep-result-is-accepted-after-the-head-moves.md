# A Deep result is accepted after the head moves

_Area: agents-jobs._

_Amends ADRs 0044 and 0060._

A Deep run takes long enough that commits land while it works, and acceptance refused any run whose diff hash was no longer the view's. A newer flow in the bucket, or a restart, lost the run for good. The person paid for the run and could read it but not use it. er now accepts it, because each accepted row already carries its own evidence: the run's id and diff hash, and the line text stamped from the diff the run reviewed (ADR 0065), which is what places it on a later diff (ADR 0114).

- **The run's own diff is what is accepted, never the current one.** The rows keep the run's hash and lines. Until a check on the current head (ADR 0142) they are marked as from an earlier review, by the whole diff rather than per file: a finding can depend on a file it does not name.
- **Acceptance still needs the run's view open, with something left in its diff.** The view is what the person judges the findings against.
- **The workflow record keeps the view each Deep run was started for**, and a new flow carries those over for every run whose files are still there. A run is matched to that view and never to whichever view happens to use the bucket. A run made before the record held this stays read only once its flow is gone, because er would have to guess the view.
- **A late acceptance counts in the review round the run started.** It adds the accepted findings to that round and leaves the later rounds and the ledger alone. Counting them in the latest round would say the newer review raised them, and moving the ledger back would undo what later rounds learned (ADR 0107).
- **Accepting wins over an arbiter's ruling that would hide the finding, also a newer one or one on a later diff.** A person chose the finding after both, and it would otherwise vanish the moment it was accepted. A ruling on another diff that keeps the finding stands, because it read newer code.

## Considered Options

- **Refuse, and offer a re-run.** Rejected: it spends the same money again and loses to the next commit in the same way.
- **Re-check every finding before accepting it.** Rejected: acceptance would wait on an agent. Validate does that after, when the person asks.

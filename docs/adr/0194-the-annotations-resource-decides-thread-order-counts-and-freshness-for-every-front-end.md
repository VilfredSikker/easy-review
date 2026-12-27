# The annotations resource decides thread order, counts and freshness for every front end

_Area: desktop-protocol._

## Context

`annotations(tab)` carries one tab's findings, threads, tour, checklist, triage and diagrams (ADR 0072). The desktop and the TUI both render it (ADR 0073). A local PR tab has two buckets, the branch's and the PR's, whose sidecars describe different diffs. If a front end re-sorted, recounted or judged freshness itself, the two front ends would disagree, and each would have to guess which bucket's tour is on screen.

## Decision

- **Order, counts and freshness are decided once, in the service.** Root threads come as open questions, then open notes, then every comment, each in stored order, with replies oldest first. File risks come riskiest first, then by path. No front end re-sorts or recounts.
- **The resource's version is the newest revision of every section it reads:** the AI section, the reviewed marks (pillar progress), the PR section and the mode (the tour's scope). A lazy diff parse moves none of them. The extras read beside the AI state (finding promotions, whether the review file exists, the other bucket's facts) are read under the AI section's stamp, so its revision covers them.
- **The other bucket exists only for a local PR tab in its branch, tour or PR view.** The working-tree views have buckets of their own that describe another diff, and a remote tab has only the PR bucket. The other bucket's sidecars are loaded as of that bucket's own generation hash (its `review.json`'s, else its newest expert, professor or triage sidecar's), so the loader merges what that bucket's own view would.
- **A diagram is fresh against either diff.** A branch bucket's diagram hashes the branch diff and a PR bucket's the PR diff, so either hash counts.
- **The other bucket's tour is the one on screen only when it is the same file.** Its diff hash and its creation time must both match, because the hash alone also matches a tour generated separately in each bucket.
- **In the branch, tour and PR views each file shows once,** under the first pillar that names it, with only the related files the diff holds, and the files no pillar names close the tour as "Other changes". The working-tree views show the pillars as written. A front end that needs the tour alone reads it from the resource, once per version.
- **A review of the same diff regrades triage, and a review of another diff says nothing about it** (ADR 0052). The regrade is computed here, so both front ends show the same priority files.

## Consequences

- A front end that sorts or counts annotations on its own drifts from the other. Fix the resource instead.
- A new input to the resource has to move one of the revisions it reads, or the page shows it stale (ADR 0072).

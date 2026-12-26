# Agent proposals wait in a pending queue; only an own-PR verification of untouched routes applies itself

_Area: agents-jobs._

_Amends ADRs 0044, 0112, 0131 and 0134._

A review job may now write an optional `proposals.json` beside its findings: memory entries with the findings or replies they came from, a knowledge doc verified at a commit, or a content change to a doc. The job reads a diff that may come from someone else's PR, so anything it writes is text an untrusted author could have steered. Memory and knowledge reach later review prompts as standing context, so a proposal stored as-is would let one PR plant an instruction for every review after it. The rules live in `er_core::proposals`.

## Decision

- **Everything waits, except one kind of verification.** A content change, a new doc and every memory entry go to the pending queue and reach no prompt until a person keeps them. A verification only restamps a doc; it adds no text, so it is the one proposal that may apply itself.
- **A verification applies itself only when all three hold.** The run is on a PR the person authored (`is_authored_by_me`, which is false while no login is known); the PR diff touches none of the doc's routes; and the merge-base descends from the doc's current stamp. The doc is then restamped to the merge-base, not to the PR head, since the merge-base is the code the doc was checked against that also exists on the default branch. Anything else waits: a contributor's PR, a local-branch run (a contributor's branch checked out locally would otherwise count as own), a doc with no stamp, no routes or a route that does not compile, a merge-base that is not an object id, and a failed ancestry check.
- **A diff that touches a route makes the verification wait,** because a PR that changes the code a doc describes is the case where the doc is most likely wrong, and the author's agent saying it still holds is exactly what a person should check. The paths checked are every path the diff touches, a rename's old path included, and the routes are the doc's own plus, for a doc that follows a part, that part's paths; a doc that follows a part the caller cannot resolve waits.
- **The file is checked whole for shape, then per item.** Over 5 memory or 5 knowledge items, or over 256 KiB, or not a JSON object, and the whole file is refused: an agent that writes too much has not followed the contract, and keeping its first five would reward the overflow. Within the caps a bad item is dropped with a note and the rest are kept (ADR 0079).
- **Evidence must come from this run.** Each evidence item must be a repeat key or reply id the host handed the run; anything else is dropped, so a proposal cannot claim support from findings it never saw. A memory entry left with no evidence is dropped, since memory is meant to record what a person decided about a finding. A knowledge change may carry none, because a section going out of date need not come from a finding.
- **Doc ids must exist, unknown keys are dropped, and text is cleaned.** Text goes through `er_core::agent_text`, which strips hidden and control characters; a memory scope is refused rather than cleaned, as routes are (ADR 0155).
- **Agents stay read-only (ADR 0112).** The host parses `proposals.json` after the contract commit, outside the bucket lock, and a bad file never fails the job.
- **A review flow commits its finders' proposals once.** Each Quick or Standard finder may stage the file. Each file is validated on its own, against the repeat keys of that finder's own findings, so one finder cannot cite another's evidence. The kept items are then merged: the same memory text or doc change (whitespace folded) or the same verification becomes one item, with its evidence joined. The flow commits the merged set in one repo transaction when it ends Done, journaled as a `review_run` with the flow `review_flow`; a flow that fails or is cancelled keeps none. Arena and Deep output is never a source. A file that fails its shape check is noted and the other finders' items are kept; only when every file fails is the run journaled as `invalid`.
- **A headless review lists its proposals and stores none (ADR 0134).** The PR bot reviews a pull request whose author is assumed hostile, and nobody is at the keyboard to keep or reject a pending item. The memory cache would also carry a stored proposal into the next run of the same pull request. So `er review --pr` validates and merges the proposals as a flow would and prints them in its report, as text and as JSON, and writes none of them to memory, knowledge or the journal. The posted summary comment does not carry them: the post job reads only the stored review, and carrying them there would need a stored file of their own.

## Considered Options

- **Apply every verification.** A verification adds no text, but a false one hides a stale doc behind a fresh stamp, and a contributor's PR could mark the docs for the code it changes as current.
- **Restamp to the PR head.** The head may never land, and a stamp on a commit that is not on the default branch makes freshness unknown once the branch is gone.
- **Trim an over-cap file to the cap.** Which five survive would depend on the agent's order, and a person would not see that the rest were lost.

## Consequences

- A person reviewing their own PRs sees docs restamped without a prompt; everyone else's proposals, and every content change, appear in the pending queue.
- Memory (ADR 0131) gains entries that started as proposals; a proposed entry is stored disabled until kept, as a condensed one already is.
- A change sent over er-mcp (`knowledge_propose`) is validated by the same rules but always waits, a verification included: an MCP call carries no PR run to check routes and ancestry against, and no run hands it evidence, so a call that sends any is refused. A bad item refuses the whole call, as `memory_add` does, because the caller is still present to fix it.

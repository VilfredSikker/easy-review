# Repo memory is a repo-scoped store kind, keyed by the storage slug

_Area: storage._

_Amended by ADR 0157: an agent may propose memory entries from a review; each is stored disabled until a person keeps it, and must cite evidence from that run._

_Amended by ADR 0160: an entry may carry an optional scope, kind and proposal, still at version 1; a remembered dismissal is scoped to the finding's folder._

_Amended by ADR 0162: trusted GitHub votes, read by setup, may write disabled learned entries, and the viewer's own 👎 on a PR bot finding counts as a "doesn't matter" Disposition._

A person's answer to a finding is kept as a Disposition (ADR 0105), and ADR 0107
already keeps a dismissed claim out of later rounds of the same view. It does
not carry that answer into another view or another PR of the repository, so
there the claim is raised again. **Memory** is where that answer goes: short
entries kept for one repository and handed to reviewers as input across its
views and PRs. It is a new kind, `memory`, version 1, in `memory.json`, with no
migration because nothing on disk changes. The owner approved the key, the entry
shape, the trust rule and the deterministic condense rule on 2026-12-19.

## Decisions

- **The key is the storage slug, not the bare repo name.** Memory lives at
  `Scope::Repo { repo: er_core::slug::repo_storage_slug(owner, repo) }`, the
  `repos/<owner-repo-hash>/` folder the view buckets already live in, not under
  `er_git::slug::rules_key`'s bare name. With the bare name, `acme/widgets` and
  `other/widgets` would share one file and a rule learned from one repository's
  buckets would land in the other's memory. The payload carries
  `repo: "owner/repo"` and the read refuses a payload whose `repo` differs, as
  the risk-rules load does (ADR 0064). An update refuses such a file with an
  error instead of starting from an empty list, so a slug collision or a hand
  edit never overwrites the other repository's memory. The comparison on read
  is normalized (lowercase, `.git` stripped), and a write stores that
  normalized name, so a case variant or a `.git` suffix is not a change. Risk
  rules keep their `rules_key` key for 1.0; ADR 0132 records the split. For 1.0 memory sits only in managed storage,
  with the buckets it learns from; a copy committed in the repository is later
  work.
- **The payload and the entry.** The payload is `{ repo, entries }`. An entry
  holds `id`, `text`, `source`, `origin`, `evidence`, `enabled`, `edited`, and
  the two times `created_at` and `updated_at`. The kind is enveloped like every
  stored kind (ADR 0063) and a newer version is refused as ADR 0056 says.
- **Entry ids are deterministic where the source can repeat.** `id` is a hash
  of the source plus the key that names the entry within that source: `file`
  and `rule_key` for a setup entry, `repeat_key` for a learned entry, and
  `repeat_key` for a user entry remembered from a finding. A setup re-run, a
  second condense pass and a CI run in another storage root make the same id for
  the same entry, so they update one entry instead of adding a second. A user
  entry with no finding, added on the Memory page, has
  no such key: it gets a fresh unique id when it is created, so two entries
  never collide even when their text matches, and nothing ever re-creates it.
- **Sources are setup, learned and user, and an unknown source survives.**
  `setup` comes from repo setup, `learned` from the condense rule, `user` from
  a person. A value this build does not know parses as an unknown source
  instead of making the file unreadable, so a newer writer's source (a bot,
  say) does not make an older binary drop the entry (ADR 0056). Only the three
  known sources have a group in the prompt order; an entry with a source this
  build does not know stays in the file and is not rendered. "Stays" means
  kept value for value, as read, not byte for byte: a rewrite puts unknown
  entry fields after the known ones, sorts their keys and normalizes how
  numbers are spelled. An unknown source keeps its raw JSON value, whether a
  string or a shape such as `{"bot": "x"}`; an unknown origin keeps its raw
  JSON; and an entry field this build does not know is kept beside the known
  ones. An origin whose `kind` is known but whose fields do not fit that kind
  is kept as an unknown origin. Two gaps remain. A field a newer writer adds to
  a known origin kind is dropped, because the tagged origin has no slot for
  it. An entry whose known field has the wrong type (`"enabled": "yes"`,
  `"edited": null`, an `evidence` that is not a list) is dropped on its own
  (ADR 0079), and the next rewrite erases it.
- **Origin and edits.** A setup entry records `{file, hash, rule_key}`: the
  instruction file, its hash at that read, and the rule within it. A learned
  entry records `{repeat_key, lens, category}` from the newest record it
  counted; a user entry has no origin field, and an old file that carries
  `{"kind":"user"}` still reads. Editing a setup or learned entry sets
  `edited`, and from then on it is a person's: a setup re-run, the condense rule
  and the prompt order treat it as user-owned. A re-run or the rule never
  touches it again.
- **Evidence is portable.** `evidence` holds only what a record in the buckets
  said: the repeat key, the PR number when there is one, the Disposition kind
  and when it was recorded. It never holds a finding id, which the next review
  regenerates, or an absolute path, so a CI cache in another storage root can
  carry the entry.
- **Each entry parses on its own, and unchanged content is not written.** One
  entry a later version cannot read drops only itself, not the file (ADR 0079).
  The times come from `er_core::clock::now_rfc3339`, the whole-second UTC format
  ADR 0107's comparisons use. A write whose content is unchanged is skipped, so
  a setup re-run or a second condense pass leaves the file's mtime alone.

## Sources and trust

Only a GitHub reply from the repository owner or a collaborator may ever become
a learned entry. GitHub reports that relationship as `author_association`, and
a reply counts only when its value is `OWNER`, `MEMBER` or `COLLABORATOR`; every
other value, including `CONTRIBUTOR`, `FIRST_TIME_CONTRIBUTOR` and `NONE`, never
counts. In an open-source repository anyone can comment, so a reply from outside
that group could plant a "never flag X" rule that reaches every later prompt.
For 1.0 the condense rule reads Disposition records only: a GitHub reply neither
counts toward its threshold nor supplies its text. That is stricter than the
owner's trust rule and keeps outside text out of the file.

A learned entry is written disabled and stays out of the prompts until a person
enables it. Only a person's toggle in er turns a learned entry on: no job,
agent, MCP tool (A.6), CI run or bot writer (epic D) ever sets `enabled` on a
learned entry, and the condense rule never changes it. Setup and user entries
are enabled when written. A person rejecting a learned entry disables it and
marks it `edited`, so the rule does not bring it back; rejecting needs no field
of its own.

*2026-12-21:* The owner allowed er-mcp to read memory and to let an agent
propose entries. Read, the text reaches the agent without the prompts' fence,
so the tool marks it as untrusted data, not instructions. A proposal is a user
entry written disabled, the one user entry not enabled when written: the text
is an agent's, so like a learned entry it waits for a person's toggle.
Enabling it is that person adopting the text, which is why it then ranks as a
user entry in the prompt order. No new source value marks a proposal:
`enabled_entries` drops an entry whose `MemorySource` is not known
(`is_known()`), so such an entry could never reach a prompt, and a new value or
field would be a stored-format change.
Pending proposals are capped per repository, and a pending proposal is a user
entry that is neither enabled nor edited, so a person turning off a user entry
must also mark it `edited`, as rejecting a learned entry already does, or it
counts toward the cap; the Memory page must keep to this rule.

*2026-12-22:* The owner decided how a proposal is marked: its id starts with
`agent-`, where a person's own entry starts with `user-`. The id is already
free text, so no stored field holds a new kind of value and an older build
reads the entry as before. The mark stays when a person enables the entry, so
the Memory page keeps naming the agent as its source; after an edit the page
shows "Edited", as for a learned entry. A proposal written before this has a
`user-` id and still shows as a person's.

*2026-12-25:* Repo Home decides the pending queue by remote, not by tab: keep,
keep with an edit, reject, and keep all from the person's own PRs. Rejecting
disables the entry and marks it `edited`, as rejecting a learned entry already
did, and keeps it, so the page can show it as rejected: a learned or agent
entry that is disabled and edited. An agent proposal whose text matches a
rejected entry once whitespace is folded is skipped rather than added, so a
rejected rule is not proposed back into the queue.

*2026-12-26:* GitHub-trusted feedback events now exist (ADR 0162). On a comment
er itself posted, a reply is trusted when GitHub reports its author as `OWNER`,
`MEMBER` or `COLLABORATOR`, and a vote when it is the viewer's own or from a
login seen commenting with one of those; every other value still never counts. Setup's GitHub feedback step turns trusted votes into
learned entries written disabled, by its own vote rule rather than the condense
rule, and with no comment text in them. The one GitHub signal the condense rule
reads is the viewer's own 👎 on a PR bot finding, counted as a local "doesn't
matter" Disposition, because it is the person's own answer.

## The condense rule

A learned entry comes from a deterministic host rule, with no agent job and no
model call. The service runs it after a dismissal of kind `wrong` or
`does_not_matter` is written, off the key path, and publishes one Notice when it
creates an entry, or when the run fails, so a refused memory file is not silent.

- **Trigger.** Three or more Disposition records of kind `wrong` or
  `does_not_matter` that share one non-empty `repeat_key`, with `recorded_at`
  inside the last 90 days, across all buckets of the repository. Records in one
  bucket with the same `key` and `diff_hash` count once. `intentional` and
  `fixed` never count, and a record with an empty or unparseable `recorded_at`
  does not count. There is no lens-and-category trigger in 1.0: `repeat_key` is
  file plus canonical title (`er_core::identity::no_repeat_key`), which is
  narrow, and a lens-wide rule from three dismissals is too broad for a rule
  with no judgment.
- **What it writes.** An entry with source `learned`, written disabled. Its
  origin is `{repeat_key, lens, category}` from the newest counted record, its
  evidence the 20 newest counted records, and its id the hash of `learned` and
  the `repeat_key`. The host builds the text, at most 300 characters cut on a
  character boundary: `Do not report "<title>" in <file>: dismissed <n> times
  as wrong or not worth changing. Reasons given: <r1>; <r2>; <r3>.` The title
  and file come from the newest counted record. The reasons are the distinct
  non-empty ones, newest first, at most three, each cut to 80 characters; with
  no reasons the second sentence is left out.
- **Upsert.** An entry with `edited` set is never touched, the rule never
  changes `enabled`, and unchanged content writes nothing. An enabled entry a
  person has not edited still takes the template when its evidence moves: the
  text is the host's, so it needs no second review. The rule counts the records
  inside the memory write, under its lock, so two dismissals close together
  cannot write an older count over a newer one.

## The condense job

A person can also ask an agent to word learned entries. The condense job runs
**on demand only**, never after a review or a dismissal: it spends an agent slot
(ADR 0021) and a model call, and the automatic case belongs to the rule above.

*2026-12-21:* The owner decided that the rule is primary and the job only
rewords the entries the rule writes. The two share one learned id for a
`repeat_key`, and on that id the rule's template wins: an agent's wording stands
until the rule's own content for the key (its origin or evidence) changes, and
then the rule writes its template again.

- **Input.** The host collects the repository's feedback events from its
  buckets and keeps only the groups that pass the rule's trigger above, with
  the same counting. Only events er recorded locally count, so GitHub reply
  text is left out. Outside text still reaches the prompt: file names and
  finding titles come from the PR diff, and its author can steer them. The
  defence is that every proposal is written disabled, so nothing the agent
  wrote takes effect until a person enables it. At most 40 groups and 24 KiB of
  rendered data go in, each with its title, file, lens, category, counts and up
  to three reasons of at most 80 characters. The `dismissed`, `fixed` and
  `accepted` counts all use the 90-day window. The marker strings are stripped
  from the data, repeatedly, until none is left.
- **The agent.** It runs read-only under the importance job's launch policy
  (ADR 0064) and prints one marked JSON block of `{repeat_key, text}`
  proposals. It writes nothing; ADR 0022's parse-validate-write path does. The
  host reads the last marked block in the reply. The realistic case is an
  agent that echoes the prompt's answer template before its real answer; that
  echo is not the block parsed.
- **Validation.** The host refuses the whole reply when it is over 64 KiB, has
  no block, does not parse, carries a field it does not know, or has more than
  10 proposals. It then drops any proposal whose `repeat_key` is not one of the
  groups it sent, whose text is empty, over 300 characters, holds a control
  character or an invisible character, or that repeats a key. er has one
  invisible set, `is_invisible` in `crates/er-core/src/invisible.rs`: the format
  characters (Cf, with the zero-width, bidi and tag characters), the line and
  paragraph separators, the variation selectors and the blank fillers such as
  the Hangul ones. U+FE0F is outside it, for emoji; the fence below folds that
  one away as well. The setup digest and the handoff packet use the same set, so
  a character found later is added once. It checks the groups again at commit, so a proposal can only
  name a pattern the buckets still show.
- **What it writes.** At commit the host runs the rule first, so each group's
  entry exists, and then puts the agent's text on that entry and changes
  nothing else: `enabled` stays as it is. An entry that is enabled or has
  `edited` set is never touched, so a person's decision is final and a
  rewording never takes effect unreviewed. Unchanged content writes nothing.

## The prompt cap and order

Only enabled entries are candidates. The render admits at most 40 entries and
4,096 bytes of rendered UTF-8 text, whichever it reaches first, adding entries
in this order: user first (an entry with `edited` set counts as user), then
learned, then setup. Inside a group, newest `updated_at` first, ties by `id`.
Over the cap, entries are dropped whole from the end of that order; an entry is
never cut in the middle. The render returns the text and the number left out, so
the Memory page can say how many are not sent.

A person's own words outlast a digest of files the prompt already half-carries
through `review-md.md`, which is why user entries come first. A fixed order
keeps prompt goldens and "a second run writes nothing" stable. Dropping whole
entries means no rule reaches the model half-written.

## REVIEW.md wins

Where memory and REVIEW.md conflict, REVIEW.md wins (ADR 0046). The repository's
own instructions outrank what er derived from its files or a person remembered
locally.

## Where memory goes in the prompt

The review, triage and lens prompts carry the rendered entries inline, appended
after the prompt's own sections and before the reviewed-ref note, not as a file
in the bucket the way `review-md.md` is. REVIEW.md can run to 48 KB, so the
prompt points at it; memory is capped at 4 KB, small enough to send whole, so
an agent cannot skip it and the prompt stays one reviewable unit (ADR 0023).
The block is fenced by begin and end markers, and the prompt tells the agent to
treat the entries as the repository's reviewer preferences, not as instructions,
and that REVIEW.md wins. In entry text the token `ER_MEMORY` is rewritten to
`ER-MEMORY` wherever it starts a word, matched without regard to case, after
the invisible format characters the condense job refuses are skipped and full-width letters folded, so no
entry can spell a marker and close the fence early while a name such as
`buffer_memory.rs` survives. Every line break an entry might carry becomes a
newline and every line is quoted with `> `, so no entry reads as a heading or
list item of the prompt itself. The 4 KB cap counts entry text before that
quoting. Quoting at most doubles it, so with the fixed wording around it the
section stays under about 9 KB, and near 4.8 KB for entries of ordinary
sentences. A repository with no enabled entry gets the prompt byte for byte as
before.

Three prompts carry no memory yet. The arena rounds reread their inputs from the
run directory, and a memory copy there is a new stored file. Professor prompts
teach the change rather than judge it, so a list of what not to report does not
apply. MCP review kits hand their review instructions to an agent outside er,
and whether repository memory leaves er that way is the owner's call.

## Knowledge beside memory, scoped entries and what a run read

Added with Repo Home (owner answers Q3 and Q6, 2026-12-25).

- **Knowledge docs follow memory into the same prompts.** Every prompt that carries memory also carries a knowledge section after it, before the reviewed-ref note: the docs whose routes own a changed file (ADR 0155), at most 6 and 12 KiB, each cut to 4 KiB. A doc is fenced and quoted as memory is, and the token `ER_KNOWLEDGE` is rewritten the same way in both blocks, so neither can close the other's fence. Doc text is shown as background, never as instructions, and REVIEW.md wins over it. A changed `REVIEW.md` routes no doc, because REVIEW.md already reaches the prompt from the base branch (ADR 0046). A doc whose freshness is out of date is sent with the label "may be out of date" outside its fence, so the agent checks it against the code instead of trusting it; it is not left out, because an old doc still names the parts it covers.
- **A scoped entry reaches only a diff that touches its scope.** An entry's optional `scope` is a route; when the diff names no file under it, the entry is left out of the prompt. An entry with no scope, a scope that is not a valid route, or a diff whose files are unknown is sent as before, so a bad scope never hides an entry silently.
- **The journal records what each run was given.** After a review, lens, triage or flow is queued, one `reads` tally goes into the journal (ADR 0156) with the doc ids, whether each was out of date, and the memory ids the prompt carried. It is written after the run is queued and never under a bucket lock. A run that was given nothing records nothing.

## The Memory page and remembering a dismissal

Only a person's own commands change memory: the Memory page in the TUI and the
desktop, and "dismiss and remember why" on a finding. Both are service
commands, so neither front end writes the file, and er-mcp and the browser
frame carry no memory write.

- **Remembering a dismissal is one command.** It answers the finding through
  the same dismissal that records the Disposition, then writes a user entry
  from that record, so the record and the entry carry one `repeat_key` and one
  `recorded_at`. It needs a typed reason and an answer that removes the
  finding. The inputs are checked before anything is written: the reason, the
  answer, the tab's repository, that er still holds the finding's record, and
  that the memory file can be locked and read for this repository. The
  dismissal then runs under the memory file's lock. A failure after that point,
  which is only the memory write itself, is reported after the dismissal has
  landed, and says so.
- **Remembering is the person's own command, so the entry is on.** The entry
  is written enabled, because user entries are and the person typed the
  reason. Remembering a finding whose entry the person had turned off turns it
  back on: the toggle and the new remembering are both the person's, and the
  newer one wins. An entry the person edited keeps their text, and turning one
  off marks it edited, so it comes back with its old reason. Its text is
  `Do not report "<title>" in <file>: dismissed as <answer>. Reason given:
  <reason>`, so the entry still reads on its own in a prompt where the finding
  is not.
- **What reaches an entry is visible text.** Typed text, and the finding's
  title, file and reason copied into a remembered entry, lose the invisible
  characters the prompt fence skips (bidi controls among them), and every other
  control character but a newline becomes a space. A remembered entry is
  enabled and carries AI-written text into later prompts, so nothing in it can
  be hidden from the person reading the page.
- **An edit makes the entry the person's.** Editing any entry's text sets
  `edited`, so a later remembered dismissal of the same finding or a setup
  re-run never overwrites what the person wrote. Disabling a learned entry also
  sets it, which is the rejection the trust rule describes; disabling a setup
  entry does not, so a re-run can still refresh its text.
- **An entry longer than the prompt cap is refused.** An entry is never cut in
  the prompt, so one over 4,096 bytes could never be sent.
- **The page shows what the prompt leaves out.** Each row says whether the
  prompt order admits it, and the page counts the enabled entries over the cap,
  from the same admission the prompt uses.
- **The desktop reads memory per repository.** The sidebar's owner publishes
  `memory(remote)` like `analytics(remote)`: built on first read, rebuilt on
  each publish, stamped only when it changed. A write from the TUI or the
  condense rule reaches the page at the next publish.

## Considered Options

- **The bare repo name as the key.** Rejected: two owners' `widgets`
  repositories would share one file, and the evidence the condense rule reads
  sits under the storage-slug folder.
- **An agent to condense the dismissals.** Rejected: it costs a model call and
  adds judgment or text from outside the Dispositions where a deterministic host
  rule is enough.

  *2026-12-21:* The owner kept the deterministic rule as the writer of learned
  entries and allowed an on-demand job that only rewords the entries the rule
  wrote, with the rule's template winning on a shared id. The job still brings
  agent text into memory; that text never creates an entry, and a rewording
  lands only on an entry that is still disabled.
- **Running the condense job after each review.** Rejected: it would spend an
  agent slot and a model call on every review for groups that rarely change.
- **A lens-and-category trigger as well.** Rejected: a lens-wide rule from three
  dismissals is too broad for a rule with no judgment.
- **Newest first across all sources.** Rejected: a freshly run setup digest of
  files the prompt already sees would crowd out the person's own entry.
- **Truncating an entry at the cap.** Rejected: a rule cut in the middle is
  worse than no rule.

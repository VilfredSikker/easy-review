# easy-review

`er` is a review tool for diffs, built for the case where an AI writes changes
faster than a person can read them. Review artifacts accumulate against a diff
and are addressed by the view that produced them.

This file is the vocabulary. It defines what things *are*. For why the system
is shaped this way, see [`docs/adr/`](./docs/adr/).

## Language

**View bucket**:
The partition of review artifacts belonging to one view of one branch. A single
tab can produce several, and artifacts from one bucket are not visible in
another.
_Avoid_: scope, namespace, section

**Local branch view**:
The view of a branch's own work — its diff against the base branch, its staged
and unstaged changes, its history.
_Avoid_: branch mode, working view

**PR diff view**:
The view of a pull request's head against its base. On a local PR tab this can
differ from the local branch view — it does whenever the branch has unpushed
commits, or the checked-out head is not the PR head — but the two are the same
diff when local HEAD is the PR head, which is the common case.
_Avoid_: remote mode, PR mode

**Sidecar**:
A file holding review artifacts for one bucket. Sidecars are written next to
each other in managed storage and are read back by both the TUI and the desktop
app.
_Avoid_: state file, cache, metadata

**Diff mode**:
Which diff a tab is currently showing. Modes are not interchangeable views of
one diff — several describe genuinely different changes.
_Avoid_: view mode, screen

**Tab**:
One independent review target, with its own diff, selection, and artifacts.
In a Route, `pr/[tab]` names a Tab by its Tab key, whatever the Tab's kind;
the route's name does not narrow the term.
_Avoid_: session, workspace, pane

**Tab key**:
A tab's identity for the life of the process, given when the tab is built and
never saved. Two open tabs on the same target have different keys, and a
restored tab gets a new one.
_Avoid_: tab id, tab index

**Route**:
A URL the desktop app can be at. It names the area, the Tab or project, the
Page and that Page's params, and it is where the reader is: nothing else
records it. See [`docs/adr/0161`](./docs/adr/0161-the-desktop-front-end-is-sveltekit-pages-and-layouts.md).
_Avoid_: view, screen, main view

**Page**:
What one Route draws, such as a Tab's Overview, Tour or Diff, the Log, or
Settings. A Page holds only the resource keys it reads itself. Not a web
page loaded in the review browser.
_Avoid_: view, screen, main view

**Layout**:
The frame that the Pages under one Route prefix share, and what it keeps
mounted between them: the app frame around every Page, a Tab's banners and
panel, the Diff and Tour lists of the review Pages.
_Avoid_: view, screen, main view

**Diff list**:
One drawn list of a Tab's files and hunks: the Diff Page's or the Tour Page's.
Each keeps its own scroll, collapsed files, selection, search highlight and
finding filters, so the two never share a cursor. The **active diff** is the
list shown now; keys, the palette and jumps from other Pages act on it. A
hidden list reads through a list gate, which holds no keys and keeps the rows
it last read. See [`docs/adr/0161`](./docs/adr/0161-the-desktop-front-end-is-sveltekit-pages-and-layouts.md).
_Avoid_: diff view, flat diff (the component, not the concept)

**Shell slot**:
A place in the app frame, such as the banner row or the right-hand panel,
that a nested Layout fills with what it draws there. What fills a slot renders
in the app frame, so it sees the app frame's context, not the filling
Layout's.
_Avoid_: portal, outlet

**Workspace**:
The state one actor owns for a single repo/worktree: the PR targets opened in
it, which one is active, and the content of each tab loaded in it, by tab key.
The actor is its only writer; readers get an immutable view published per
revision.
_Avoid_: tab (a tab is a review target), project, session

**Resource**:
A versioned piece of published state with one writer. The writer stamps a new
version each time it replaces the content, and a reader that holds an older
version refetches it.
_Avoid_: snapshot, slice, model

**Record**:
State the backend holds and builds a resource or a wire type from, saved or
in memory. The record and the type a reader receives keep different names,
so code that maps one into the other reads plainly.
_Avoid_: snapshot, state

**Notice**:
A message the backend tells the person once, such as a settings editor's
soft warning. It has no resource to refetch, so it travels as its own event,
and the frontend shows each one once.
_Avoid_: notification (a native OS alert), toast (how a notice is shown)

**Finding**:
A remark an AI review produced about a specific place in the diff. Findings
belong to the AI that wrote them; a person reads them and acts, and does not
edit them.
_Avoid_: issue, comment, annotation

**Code fix**:
The lines a finding says to replace and the lines that replace them, offered
only while they match the code.
_Avoid_: patch (validation's word), suggestion (the prose field), autofix

**Lens**:
Who produced a finding — an expert id, `general`, `professor`, or `arbiter`. A
finding merged from several producers carries all of them.
_Avoid_: agent, source, producer

**Category**:
What kind of defect a finding describes — `correctness`, `security`,
`performance`. Told apart from the lens deliberately: one is about the finding,
the other about who wrote it.
_Avoid_: label, tag, type

**Confidence**:
How much a finding's grade can be trusted, in four levels, the lowest reserved
for claims a validation pass disproved. A producer grades its own finding; an
arbiter pass replaces that grade with one from something that read the code, so
the number means different things depending on whether that pass has run.
_Avoid_: severity, priority, score

**Pre-existing**:
A flag on a finding saying the bug is real but the change did not introduce it,
so it is drawn apart from the change's own findings. It records who wrote the
bug, not how sure the reviewer is.
_Avoid_: legacy, old bug, outside diff

**Mark**:
The one word a finding is drawn with: Important, Nit or Pre-existing. It is
worked out once from the Pre-existing flag and then the severity, and never
stored, so both front ends draw the same word for the same finding. Professor
insights and mentorship praise carry none, since all of them would read Nit.
_Avoid_: label, tag, badge

**Gate**:
The lowest Confidence a view will draw, and the ordering that compares the two
(the code's `trust_rank`, where the lowest number is the most trusted). It
follows the review rather than a remembered choice — an arbiter's grades move
it — and holds still once a reviewer sets it by hand. Separate from Confidence:
a grade is a claim about one finding, a gate is a policy over all of them.
_Avoid_: threshold, cutoff, severity filter

**Question**:
Something the reviewer wants answered. Private to the reviewer, and it never
reaches a pull request.
_Avoid_: query, TODO

**Note**:
An instruction the reviewer intends to hand to an agent. Private, like a
question, and distinct from it by intent rather than by storage.
_Avoid_: todo, task, action item

**GitHub comment**:
A review comment belonging to a pull request, which syncs with GitHub in both
directions. Distinct from a question or a note, which are private by
construction.
_Avoid_: PR comment, review comment, thread

**Document anchor**:
Where a question or note made from the desktop Preview sits when its line is
outside the diff: a line of the whole file, with no hunk. It will follow edits
to the file's text, never the hunks, and be Detached when its line is edited
away or repeats with nothing to single it out. It never gains a hunk. See ADRs 0041
and 0114.
_Avoid_: preview comment, off-diff comment

**Browser annotation**:
A reviewer's note on an element or region of a page in the review browser,
kept in the view bucket with a number that is never reused. Agents read it as
the reviewer's words beside untrusted evidence from the page. See ADR 0150.
_Avoid_: UI annotation, pin

**Promote**:
To turn a private question or note into a GitHub comment. The move is
deliberate, one-way, and always an explicit act by the reviewer.
_Avoid_: publish, share, export

**Reviewed**:
A file the reviewer has finished with. Reviewed files are hidden or dimmed, and
the status is cleared automatically when that file's diff changes, so it never
outlives the content it was given to.
_Avoid_: approved, done, checked

**Stale**:
Said of an artifact whose diff has moved since it was produced: a *finding* or
a tour generated against a diff that no longer matches, or an approval whose
commit is older than the PR head. It says nothing about whether an anchor can
still be found; that is Detached. The stored anchor value `lost` and the wire
field `stale` keep their names. It does not cover a knowledge doc, whose age is
its Freshness. Repo Home's filter for those docs reads "Out of date"; "Stale"
appears there only as the name of the out-of-date threshold.
_Avoid_: outdated, invalid, expired

**Detached**:
An annotation whose anchor can no longer be found in the current diff or file,
of any kind: finding, question, note or comment. The stored anchor value `lost`
and the wire field `stale` on a comment keep their names. See ADR 0114, which
lands with the ER-188 PRs.
_Avoid_: outdated, lost, orphaned

**Log**:
A tab's review items and the commits between them, shown in time order: each item with its status, code at the time and events since. Closed items stay, dimmed. Statuses are open, changed since, resolved, dismissed and detached; dismissed is a finding with a Disposition other than fixed, and no new term is added for it. It is a Page of its Tab; the Overview's activity timeline keeps its own name. It records review items; the Journal, which records a repo's writes, is a different thing. See [`docs/adr/0135`](./docs/adr/0135-the-log.md).
_Avoid_: history, timeline, activity

**Changed since**:
Said of an item that is still placed and whose own lines now differ from its code at the time. Unlike Stale, where the diff a finding or tour was made against has moved (by hash), and unlike Detached, where no place is found: the item is placed, and the text of its own lines differs. The wire field is `changed_since`; GitHub's stored `outdated` field keeps its name (ADR 0114). See [`docs/adr/0135`](./docs/adr/0135-the-log.md).
_Avoid_: outdated, modified, stale

**Code at the time**:
The code an item was written against, saved with it: the text of every line the item covers, or its line text with the saved context when that is empty. Shown in the Log and the handoff; an older item with none says "no saved code". See [`docs/adr/0135`](./docs/adr/0135-the-log.md).
_Avoid_: snapshot

**Handoff packet**:
The prompt that Copy as prompt builds from the items a reviewer picked: each item's Ask, file and lines, its text quoted, and its code at the time. er copies it to the clipboard and never sends it anywhere itself. See [`docs/adr/0138`](./docs/adr/0138-the-handoff-packet-quotes-every-item-line.md).
_Avoid_: export, send to agent

**Linked commit**:
A commit that names an item: the commit an MCP resolve recorded, or one whose `Er-Item:` trailer gives the item's id. Shown as an event on the item in the Log. The link itself never resolves an item or changes its status, and no commit is linked for touching an item's lines. See [`docs/adr/0140`](./docs/adr/0140-a-commit-links-an-item-only-when-nothing-else-is-meant.md).
_Avoid_: fix commit, related commit

**Tour**:
A guided walkthrough that reorders a diff into a narrative. A tour is bound to
the diff it was generated from, and is regenerated rather than edited when that
diff moves.
_Avoid_: guide, walkthrough, explainer

**Pillar**:
One section of a tour — a group of related changes presented together.
_Avoid_: section, chapter, group

**Arena**:
A review run in which several reviewers work the same diff independently and
their findings are then judged against each other. Chosen when a single pass is
not trusted enough to act on.
_Avoid_: tribunal, multi-review

**Panel**:
The reviewer stage of an arena run: each reviewer is one agent job working the
same diff, and its rounds cross-check the findings before the arbiter rules.
The panel is a stage of the workflow, not another name for the whole arena. See
[`docs/adr/0061`](./docs/adr/0061-panel-runs-reviewers-as-jobs.md).
_Avoid_: review board, jury, tribunal

**Triage**:
A cheap first pass that classifies a diff and recommends where to look, without
reviewing it. Its output routes review effort; it is not itself a review.
_Avoid_: scan, summary, overview

**REVIEW.md**:
A repository's instructions to its AI reviewers, written by its owners: what
counts as important, what not to report, which paths to skip. Read from the
base branch, never from the change under review. It is input to the agent;
er never reads it as configuration.
_Avoid_: review config, review settings

**Instruction file**:
A repository file that tells agents how the project works: `REVIEW.md`,
`CLAUDE.md`, `AGENTS.md`, `CONTEXT.md`, the ADRs under `docs/adr/`, and Cursor
rules. Repo setup reads them from the default branch; they are input to agents,
never er configuration.
_Avoid_: docs, guidelines, context files

**Arbiter**:
A pass that judges findings other reviewers produced: merging duplicates,
regrading confidence, and dropping claims it cannot substantiate. It records its
rulings beside the findings rather than editing them, so the disagreement stays
legible. See [`docs/adr/0035`](./docs/adr/0035-arbiter-verdict-overlay.md).
_Avoid_: judge, validator, moderator

**Disposition**:
How a person answered a finding they dismissed or resolved: fixed, wrong,
intentional, or doesn't matter, with an optional reason. er keeps it beside
the findings, and it outlives the finding it answered. See
[`docs/adr/0105`](./docs/adr/0105-findings-keep-a-disposition.md).
_Avoid_: outcome, answer, verdict, ruling, response, resolution

**Memory**:
A repo-scoped set of short entries that reviews read as input: what repo setup
took from the repo's instruction files, what repeated dismissals taught, and
what a person wrote. It is rendered into a prompt in a fixed order and
capped, and a learned entry, like an entry an agent proposes, stays disabled
until a person enables it. Each entry may carry a Memory kind. It holds no
docs about the code: those are knowledge docs. See
[`docs/adr/0131-repo-memory.md`](./docs/adr/0131-repo-memory.md).
_Avoid_: preferences, rules (see **Risk rule**), lessons, profile (see **Repo profile**)

**Memory kind**:
What a memory entry asks of a review, labelled Check (look for this), Skip
(do not report this) or Fact (know this). The labels are never "Review rule"
or any other "rule", because a rule is a Risk rule.
_Avoid_: rule type, review rule, category (see **Category**)

**Repo setup**:
The run that reads a repo's instruction files from the default branch and
writes its repo profile, risk rules, setup memory entries and setup knowledge
docs. A re-run replaces the setup memory entries and docs the previous run made;
user and learned entries, docs from other sources, and any entry or doc a person
edited, are left alone. It is offered, never started unasked.
A run is one Journal entry, which lists its steps: what each read or wrote, the
agent it ran, how long it took and its result. A run can be undone: each area
it wrote goes back to what it was before the run, unless it changed since. See
[`docs/adr/0132-repo-setup.md`](./docs/adr/0132-repo-setup.md) and
[`docs/adr/0159`](./docs/adr/0159-setup-writes-knowledge-and-the-map-records-its-run-and-a-run-can-be-undone.md).
_Avoid_: onboarding, initialization, index

**GitHub feedback**:
The repo setup step that reads how people answered er's own comments on past
PRs, Votes above all, and proposes Skip memory entries from them. It runs in a
repository's first setup run and again only when the person picks "Read
again"; nothing runs it in the background. Its entries are learned entries,
written disabled, so they wait in "Waiting for you", and the run's undo removes
them. The same signals on open PRs are read directly from the comments er
already fetches. See
[`docs/adr/0162`](./docs/adr/0162-github-feedback-is-read-once-by-setup-and-directly-from-ers-own-comments.md).
_Avoid_: harvest, sweep, GitHub sync

**Vote**:
A 👍 or 👎 on a comment er posted to GitHub. It counts only when it is the
viewer's own or from a login seen commenting as owner, member or
collaborator, never a bot's, and a PR author's vote on their own PR does not
count toward Skip unless the author is the viewer. The viewer's own 👎 on a PR bot finding counts as a "doesn't matter"
Disposition.
_Avoid_: reaction, like, upvote, rating

**Repo profile**:
The facts repo setup scanned about a repo: its languages, frameworks, build and
test commands, and its instruction files with their hashes. See
[`docs/adr/0132-repo-setup.md`](./docs/adr/0132-repo-setup.md).
_Avoid_: repo metadata, manifest, settings

**Repo Home**:
The desktop's pages for one repository: Overview, Architecture, Knowledge,
Memory, Analytics, Activity and Setup. Each is a Page under the project's
Route, `repo/[project]`, keyed by project and never by a Tab, and it shows only
what belongs to the repo, never to one branch or PR, and no Tab is active while
it shows.
The sidebar's "Home" row, first under each project, opens it.
It is for one person: there are no teams, members or roles. See
[`docs/adr/0154`](./docs/adr/0154-repo-home-is-a-main-view-keyed-by-project.md).
_Avoid_: dashboard, repo overview, project page

**Knowledge doc**:
A repo-scoped note about how part of the code works, with its routes, stamped
with the commit it was written or last checked at. Reviews read the docs whose
routes match the files they review. Unlike an instruction file, it lives in
managed storage, not in the repo.
_Avoid_: wiki page, doc file, knowledge file

**Doc route**:
A path glob that ties a knowledge doc to the files it describes. Where several
docs route the same file, the most specific route wins. The Knowledge page
labels them Routes and the knowledge ADRs call them routes; it is not a
**Route**, which is a desktop URL.
_Avoid_: path, scope, mapping

**Freshness**:
How much of a knowledge doc's routed code has changed since its stamp, as the
share of routed lines changed: current, aging, out of date, or unknown when it
cannot be computed. The engine works it out from git with no agent, and an out
of date doc is offered a refresh.
_Avoid_: staleness (see **Stale**), age, drift

**Commits since stamp**:
How many commits the default branch has gained since a knowledge doc's stamp,
whatever they touched. It says how long ago a doc was checked; freshness says
whether its code moved.
_Avoid_: doc age, staleness

**Proposal**:
A change an agent suggests to memory or knowledge from a review: a new memory
entry with the findings or replies it came from, a doc verified at a commit, or
a section that no longer matches the code. The host checks and stores it;
agents never write it themselves.
_Avoid_: suggestion (a finding's prose field), patch, draft

**Pending queue**:
The proposals waiting for a person to keep, edit or reject them. A proposal's
text reaches no prompt until a person keeps it, so text from an untrusted PR
cannot become a standing instruction. Repo Home labels it "Waiting for you" on
the Memory page and shows it per doc on the Knowledge page. The Overview's PR
list uses the same words for PRs waiting for your review, which is not this.
_Avoid_: inbox (see the Inbox view), review queue, backlog

**Journal**:
The repo's record of every write to knowledge, memory, the map and setup: what
changed, in which area, what triggered it (a review, the user, a setup run or
the watcher) and the result. Repo Home's Activity page shows it, and may be
labelled "Activity"; it is not the Log.
_Avoid_: log (see **Log**), history, audit trail, activity feed

**Read tally**:
The journal's note of what one review run was given: the knowledge docs, with
whether each was out of date, and the memory entries its prompt carried. It is
not a journal entry, because nothing was written.
_Avoid_: usage log, read receipt, hit

**er Map**:
The architecture map of a repo, built from the facts the er-arch extractor
writes at a commit, with no agent. Repo Home's Architecture page shows it.
_Avoid_: architecture graph, dependency graph, code index (see **Code index**)

**Part**:
A named group of a repo's files on the er Map, given by its paths. A part's
importing parts are the parts that hold an Importer of one of its files. Its
paths can serve as the routes of its knowledge doc.
_Avoid_: module, component, layer, dependent

**Central part**:
A part that depends on most of the other parts and starts a large share of the
references between them. It is too big when it also holds a large share of the
code.
_Avoid_: hub (see **Hub**), core, god module

**Map lens**:
One way of colouring the er Map at a time: the plain map, a PR, the release
compare, or doc freshness. Told apart from **Lens**, which names who produced a
finding.
_Avoid_: bare "lens" outside the er Map, overlay, view, mode

**Port bypass**:
A call to git, the disk or an outside service from a part other than the one
the repo's model names as the port for it, unless an exception allows it.
_Avoid_: layering violation, leak, shortcut

**Outside system**:
Something a part calls that the repo does not hold: a service, a process, the
disk, the network or another process over IPC. The er Map draws outside systems
in their own band and labels each by the name the extractor gave it.
_Avoid_: external, dependency, third party

**Upward call**:
A call on the er Map from a part to a part in a higher layer that no exception,
answered command or request allows. With inferred layers it only points up;
only layers declared in `architecture.json` make it break a rule.
Inside a part, a folder that imports one nearer the part's entry also points
up, since folders have no declared layers.
_Avoid_: layering violation, back edge, reverse dependency

**Exception**:
An entry in `architecture.json`'s `rules.exceptions` that allows one call on
the er Map, so it is neither a **Port bypass** nor an **Upward call**. "Mark as
on purpose" writes one for the call it names.
_Avoid_: allowlist entry, waiver, suppression

**Inside a part**:
The er Map drawn one level into a part: its folders and files, ranked by how
far each is from the part's entry, with the parts around it drawn dashed above
when they call in and below when it calls out. Those parts are its doors.
_Avoid_: drill-down, sub-map, zoom

**Change strip**:
The sentence and row of items above the er Map in the PR and release
**Map lenses**: what the change adds, removes, moves and breaks, each item a
jump to the part or call it names. The parts and calls it lists are read at
both sides, the PR's head against its merge base or main against the release.
_Avoid_: summary bar, diff bar, change list

**Call site**:
A file and line where one part references another on the er Map. A call
between two parts keeps a few of its sites, from its busiest files first.
_Avoid_: usage, occurrence, reference location

**Review round**:
One counted Review of a view, from the flow's start to its end. Rounds are the
generations a dismissed or promoted claim is kept from coming back in. After the
first, a round re-checks only the files whose diff moved (a changes-only round).
See [`docs/adr/0107`](./docs/adr/0107-review-rounds-converge.md).
_Avoid_: pass, iteration, cycle, bare "round"

**Step back**:
The item er shows instead of starting a Review once three Review rounds in a
row each left an Important finding open. It lists the defect patterns those
rounds kept raising; "Review everything again" starts a round past it.
_Avoid_: round limit, cooldown

**Defect pattern**:
The mistake a finding is one instance of, named in a few words, so the same
mistake made in several places reads as one claim with its sites.
_Avoid_: class, bug type

**Review flow**:
The default AI review whose triage picks a depth and lenses, whose finders run,
and whose arbiter grades their findings. A run is bound to its starting diff
hash. Deep requires cost confirmation and explicit result acceptance, which
stays open after the head moves; findings accepted then are marked as from an
earlier review until Validate checks them. See
[`docs/adr/0141`](./docs/adr/0141-a-deep-result-is-accepted-after-the-head-moves.md).
_Avoid_: pipeline, auto-review, full review

**PR bot**:
The review flow run headlessly in CI on every push to a pull request, posting
its Confirmed findings as comments that it edits rather than repeats on the
next push. Its agents never hold the GitHub token; only `er` posts. See
[`docs/adr/0134`](./docs/adr/0134-headless-pr-review.md) and
[`docs/adr/0137`](./docs/adr/0137-agents-never-hold-a-github-token.md).
_Avoid_: CI review, review action, auto-review

**Workflow record**:
The durable `workflow.json` for a review bucket: one stage per planned piece of
work with its status, the artifact it wrote, and the diff generation it ran
against. It lets a crash leave the finished stages readable and the rest
offered for a re-run. See [`docs/adr/0060`](./docs/adr/0060-workflow-record.md).
_Avoid_: flow state, checkpoint, resume file

**Depth**:
The review spend chosen by triage: Quick, Standard, or Deep. It is distinct
from a file's Tier.
_Avoid_: level, mode, effort

**Model group**:
The exact models allowed to run a Review stage. Fast covers triage and Quick,
Standard covers most reviews, and Advanced covers Deep and the arbiter.
Standalone actions keep the default model in Settings. See
[`docs/adr/0045`](./docs/adr/0045-review-model-groups.md).

**Risk rule**:
A declared rule mapping a path, glob or file type to a Tier. A repo's own rules
come first, then the user's rules for every repo; within each, the most specific
rule wins. Declared rather than computed, so ranking works before any review has
run, and generated by an agent that reports how much of the tree each tier
covers. See [`docs/adr/0036`](./docs/adr/0036-importance-as-declared-config.md)
and [`docs/adr/0048`](./docs/adr/0048-risk-rules-merge-importance.md).
_Avoid_: importance (the earlier name), priority, weight, blast radius

**Tier**:
How closely a file needs reading: `high`, `med`, `low`, or `ai`. A risk rule
sets it; `ai` means no rule fixed one, and the review rates the file from what
its change does.
_Avoid_: level, rank, class, importance

**Reach**:
How much existing code a change touches: `isolated` (new code that nothing
existing calls into, apart from its wiring), `contained`, or `broad`. Judged
by triage from the engine's change facts, and weighed into risk. A tier is a
standing property of a path; reach is a property of one diff. See
[`docs/adr/0039`](./docs/adr/0039-reach-is-judged-from-engine-facts.md).
_Avoid_: blast radius, impact, scope

**Code index**:
A proposed cache of a repo's definitions and the references to them, built from
tree-sitter, that would feed caller facts. It is not built: the 1.0.0 spike
missed its accuracy targets, so ADR 0133 records a no-go.
_Avoid_: call graph, symbol table, tags file

**Caller**:
A reference outside the diff to a name the diff changes. A reference in file F to
name N is a caller of the definition in file D when D holds the only definition
of N in the repo, or F imports D; otherwise it is ambiguous and is reported by
count only.
_Avoid_: blast radius, dependent, downstream

**Importer**:
A file that imports another, which is how a reference in one file resolves to a
definition in another — a Rust use path, a TS/JS relative import, or a tsconfig
path.
_Avoid_: dependency, module path, include

**Guard**:
A switch that keeps new code from running until someone turns it on: a
feature flag, a permission check, a config switch, a route nothing links to
yet. It counts toward reach only with evidence, meaning the `path:line` where
it is checked. Distinct from a **Gate**, which is a confidence policy.
_Avoid_: gate, flag (a flag is one kind of guard)

**People needed**:
How many people should read a change before it merges: no person, one person,
two people, or unknown. Worked out from the triage, the changed paths, the
author and per-repo rules; unknown when triage gave no usable risk. It is a
label for the reader and changes nothing else. See
[`docs/adr/0109`](./docs/adr/0109-people-needed-is-a-display-label.md).
_Avoid_: tier, risk tier, approval level, level

**File kind**:
What a changed file is for review accounting: `production`, `test`,
`storybook`, `generated`, or `docs`. Built-in conventions decide it unless the
repo's `[file_kinds]` table says otherwise. The **code** line count is the
`production` lines alone.
_Avoid_: category, file type (a file type is an extension)

**Checklist**:
A list of outcomes a reviewer works through for one view — the schema changed,
the tests cover it, the public surface did not move — rather than a list of
places to read. Informational: an unchecked item blocks nothing.
_Avoid_: todo list, tasks, steps

**Hub**:
A modal list of actions or settings opened from a key. Distinct from an overlay
that displays information rather than offering choices. A part many others
import is a Central part, never a hub.
_Avoid_: menu, dialog, palette

**Base hint**:
A notice that the branch's detected base differs from the base its pull request
targets. It informs; it does not switch anything.
_Avoid_: warning, mismatch, conflict

**Watched file**:
A file that git ignores and that the reviewer has asked to see anyway, tracked
against a saved baseline.
_Avoid_: untracked file, ignored file, extra file

**Agent slot**:
A permit to run one AI subprocess. Slots exist so a burst of review actions
cannot start more agent processes than the machine or the provider will
tolerate.
_Avoid_: worker, thread, lock

**AI Hub**:
The set of AI actions `er` offers over a diff. The hub builds the prompt and
runs the agent; it does not itself reason about the code.
_Avoid_: AI panel, copilot, assistant

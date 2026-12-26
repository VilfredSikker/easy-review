# Repo Home: one page per repository in the desktop app

## In plain terms

- **What changed.** Each repository in the desktop sidebar now has a Repo
  Home, with seven pages: Overview, Architecture, Knowledge, Memory,
  Analytics, Activity and Setup. Open it from the house button beside a
  project in the sidebar, from the project's menu, or with "Repo home" in the
  command palette. It shows what belongs to the repository, never to one
  branch or PR, so switching tabs or checking out another branch leaves it as
  it was.
- **What you need to do.** Nothing, unless you want the Architecture page:
  it needs Node 18 or later, or Bun, on your PATH. Everything else works as
  installed.
- **The per-PR Overview is smaller.** Its review analytics and memory
  sections are now links to the matching Repo Home pages.

## The pages

### Overview

A summary of the other pages, in cards:

- **Pull requests** you opened here and the ones waiting for your review.
- **Needs a decision**: findings across this repository's PRs that still
  need a decision.
- **AI runs**: what is running now for this repository, and what finished
  while the page was open, with an estimated cost.
- **Knowledge base**: docs out of date or aging, each with a refresh.
- **Memory proposed by agents**: entries waiting for you.
- **What agents changed here**: the newest Journal entries an agent caused.
- **Last 30 days**: the headline review numbers.

### Architecture

The er Map of the repository: its parts, how they call each other, and what
er Map found (layering, central parts, port bypasses and unreferenced
folders).

- **Extract** builds the map from the default branch's head. **Import
  architecture.json** loads one you made elsewhere.
- **PR overlay** marks the parts an open PR changes and the parts that import
  them. A PR whose head is not in your local clone says "open the PR to fetch
  it"; Repo Home starts no fetch of its own.
- **Main vs release** compares the default branch's parts with the newest
  `release/v*` branch's, when the repository has one.
- Each part shows whether its knowledge doc is current.

### Knowledge

Docs about how parts of the code work, each with its routes (path patterns)
and the commit it was written or last checked at.

- **Freshness** is the share of the routed lines that changed since that
  commit: current, aging, out of date, or unknown. er works it out from git
  with no agent. A doc is out of date once 30% of its routed lines changed
  (the threshold is set per repository on the Setup page), and aging from
  half of that.
- **Refresh with an agent** drafts new text for one doc. The draft waits for
  you; it is never applied by the run. **Mark as checked** restamps a doc at
  the default branch's head without changing its text.
- **New doc** and **Edit** write a doc yourself.
- Reviews read the docs whose routes match the files they review.

### Memory

Repo memory, now with a page of its own.

- **Waiting for you**: entries agents proposed, with the findings they came
  from. Keep, edit, or reject each one.
- **Kept**: the entries reviews read. Each may carry a scope (a path pattern)
  and a kind: Check, Skip or Fact. A disabled entry stays but is not sent to
  reviews. Each row shows how often reviews used it in the last 30 days.
- **Rejected**: what you turned down.

### Analytics

Counted from this repository's review history on this machine, over a range
you pick: how findings ended, reviews by depth, the categories most often
dismissed, and breakdowns by flow, by kind of finding and by part of the er
Map. "Is memory helping?" counts the proposals you kept and rejected, and
how many recorded reviews carried memory or read an out-of-date doc.
**Export CSV** saves the tables.

### Activity

The Journal: every write to this repository's knowledge, memory, map and
setup, with what triggered it (a review run and its PR, you, a setup run,
the watcher, a map extract or an er-mcp call) and its result, such as
applied, waiting for you, kept, rejected or undone. Filter it by trigger and
area; **Show older** pages further back.

### Setup

What repo setup knows about this repository: the repo profile, the
instruction files at the default branch and whether each changed since the
last run, and the last run itself, step by step, with the agent each step
used and how long it took.

- **Run setup** is offered, never started on its own.
- **When to suggest running it again** holds three switches, all on: an
  instruction file changes, a doc's routes change past the threshold, and a
  review finds a doc out of date. Each only offers; none starts anything.
- **The threshold** beside "A doc's routes change past the threshold" sets
  this repository's out-of-date line for knowledge docs.

## Two new files in managed storage

Repo Home adds two files per repository, beside `memory.json`, in the
repository's folder of er's managed storage. Neither is in your repository.

- **`knowledge.json`** holds the knowledge docs and the proposals waiting for
  you. A person's docs cannot be rebuilt, so a damaged file is never written
  over: the Knowledge page says it can't be read and nothing there can be
  changed until the file is fixed or moved.
- **`activity.json`** holds the Journal. It keeps up to the newest 1,000 entries.
  A damaged journal never blocks a change: the change goes through, the
  missed entry is reported, and the Activity page offers **Start a new
  journal**, which is the only way past the damage.

A third file, `arch-map.json`, caches the last four er Map runs. It is a
cache: a damaged one is replaced by the next extract.

## Proposals and the trust rule

A review may now propose changes to memory and knowledge: a memory entry with
the findings it came from, a knowledge doc that still holds at a commit, or
new text for a doc. Agents still write nothing themselves; er checks each
proposal and stores it.

- **Everything waits for you except one kind of check.** New text, a new doc
  and every memory entry wait on the Knowledge or Memory page, and reach no
  review prompt until you keep them. This is what stops text in someone
  else's PR from becoming a standing instruction for every later review.
- **A doc check applies itself only on your own PR,** when the PR touches
  none of the doc's routes and the doc's commit is in the PR's history (at or
  before its merge base).
  The doc is then restamped at the merge base. A contributor's PR, a review
  of a local branch with no PR, and every other case wait. A proposal from a
  contributor's PR says so.
- **A headless review (`er review --pr`) lists its proposals** in its report
  and stores none of them.
- **er-mcp gains `knowledge_get` and `knowledge_propose`.** What an MCP
  client proposes always waits, a doc check included.

## er Map needs Node or Bun

er Map runs the extractor that ships inside the app, at a commit of the
default branch, never on your working tree. It runs on Node 18 or later if it
is on your PATH, and on Bun if Node is not. Neither ships with er. Without
either, the Architecture page says what to install, and Import still works.
`~/.bun/bin` is added to the PATH er searches, because an app started from
the Dock or a launcher does not get your shell's PATH.

The extractor runs with a cleared environment, from a folder in managed
storage, so nothing in the repository (a `.env`, a `bunfig.toml`) or in your
shell's variables reaches it. A run stops after 60 seconds. It does not take
an AI agent slot.

Once a repository has a map, a new commit on its default branch re-extracts
it. A repository nobody mapped never starts Node or Bun on its own. Repo
setup extracts the map too, and skips that step when neither is installed.

## Undo a setup run

A setup run is now one Journal entry with its steps, and it can be undone
from the Activity page (**Undo this run**). Undo puts each memory entry, the
repo profile, the risk rules and each setup knowledge doc back to what it was
before the run. Its limits:

- **Only what is still as the run left it is put back.** Anything you edited
  since the run is kept, and the undo lists it as skipped.
- **The map and a cleared "Not now" are not undone.** The map is a cache the
  next extract replaces.
- **Old runs can't be undone.** Once the Journal's 1,000-entry ring drops a
  run, or when a run's undo record was too large to keep, the run says "This
  run can't be undone."
- **An area that fails stays undoable.** If memory or knowledge can't be
  written, you are told which, and undoing again retries them.
- Undoing the first setup run removes the profile it wrote, so setup is
  offered again.

## Changes from outside the app show within 2 seconds

A change made in the app shows at once. A change written by another process,
such as er-mcp or `er setup` in a terminal, shows on the next check, within
2 seconds. The same check notices a new commit on the default branch, which
updates freshness, re-extracts a mapped repository and checks again whether
setup is out of date. A commit on any other branch changes nothing here.

## Known limits

- **Knowledge does not show how often reviews read a doc.** The design's
  "Read by N reviews" is not built.
- **AI runs on the Overview shows only runs that finished while the page was
  open.** er drops a finished run from its list after 8 seconds.
- **The Overview does not show "a memory entry for this is waiting" or
  "verified by N runs".** No data supports them yet.
- **AI runs lists review tasks only.** Arena runs name no repository, so
  they are not shown.

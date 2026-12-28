# A headless PR review runs the default flow in CI and posts only Confirmed findings

_Area: agents-jobs._

_Amended by ADR 0157: a headless review lists its finders' proposals in its report and stores none of them._
_Amended by ADR 0162: a line comment's marker is v2, which adds the lens and category; a v1 marker is still matched._

The **PR bot** reviews every push to a pull request from a GitHub Actions job,
with no person at the keyboard, and posts what it found as comments on that
pull request. The job runs code the pull request's author wrote and agents
that read text the author wrote, so the author is assumed to be hostile, and
nobody is there to answer a prompt. ADR 0137 records how the GitHub token is
kept from the agents; this record covers what runs and what posts.

Built: the Deep cap, the arbiter rule, the Confirmed and Important filter and
the re-push listing, in `er review --pr` (ER-140b, ER-141b) over the pure
posting plan in `crates/er-core/src/pr_bot_post.rs`, and the workflow: the
action in `action.yml` and the example in `docs/examples/pr-bot.yml` (ER-142).

## Decisions

- **The default review flow, capped at Standard.** The job runs the review
  flow of ADR 0044: triage picks a Depth and lenses, the finders run, the
  arbiter grades them. Deep is never run headlessly. It needs a cost
  confirmation and an explicit acceptance of its result, and in CI nobody can
  give either; answering them automatically would remove the two checks that
  make Deep safe to run. When triage picks Deep the job runs Standard and says
  so in the summary.
- **The storage root is a fresh directory per job.** `ER_STORAGE_ROOT` (ADR
  0003) points into the runner's temporary directory, so the job starts with
  no sidecars and leaves none behind. What a re-run needs is read back from
  the pull request, not from a cached bucket: a cache would carry one run's
  output into the next, and a post that found an earlier run's stored review,
  after a review that failed before storing its own, would post that review
  against the new commit.
- **Memory is the one thing carried between runs.** The review job restores
  the repository's `memory.json` (ADR 0131) from the Actions cache before the
  review and saves it after; nothing else in the storage root is cached, and
  no code index is (ADR 0133). The trust boundary is the cache's own scope:
  Actions keeps a cache that a `pull_request` run saves to that pull request's
  merge ref, so a run reads only memory saved by earlier runs of the same pull
  request or by its base branch. A file a prompt-injected agent rewrote
  therefore reaches only later reviews of the pull request whose author
  injected it, who can inject each run directly anyway; fork pull requests get
  no run at all.
- **The agent CLI authenticates with an API key held as an Actions secret.**
  The provider's key (for example `ANTHROPIC_API_KEY`) is a repository or
  organisation secret, passed only to the review step's environment. The agent
  needs its own key and can read it. GitHub gives no secrets to `pull_request`
  runs from forks, so a fork's pull request is skipped with a notice. The
  workflow never runs agents under `pull_request_target`, which hands secrets
  to a run over the fork's code.
- **Cost is bounded by limits the flow already has.** No Deep, the per-agent
  timeout (`ai_hub.agent_timeout_secs`), the agent slot caps of ADR 0021, and
  the job's `timeout-minutes`. `er` keeps no token or money budget of its own:
  the agent CLIs do not report spend in one form, and a spend limit on the API
  key at the provider holds even when `er` is wrong.
- **Only Confirmed findings post.** In CI the Gate is fixed at
  Confirmed, rather than following the review as it does in a view: a public
  comment pings people and is not taken back cheaply, and nobody is there to
  move the Gate by hand. A Confirmed finding marked Important gets a line
  comment when its lines are in the diff, and a line in the summary's list of
  findings outside the diff otherwise. Nits and Pre-existing findings are only
  counted in the summary. Tentative, Informational and Dropped findings never
  post. If the arbiter stage did not finish, no line comment posts and the
  summary says the review is incomplete.
- **A re-push edits comments instead of adding them.** Each line comment ends
  with `<!-- er-finding:v1:<key> -->`, where the key is the finding's
  no-repeat key (file and title), and the summary carries its own marker. A
  run lists the pull request's comments from the bot (ADR 0137 says which
  count), matches them to this run's findings by key, edits a comment whose
  text changed, leaves an identical one alone, creates the rest, and lists a
  finding no longer raised in the summary instead of deleting its comment, so
  a reply under it survives. The summary is one comment edited in place.
  Because the next run reads GitHub rather than a record of its own, a create
  whose outcome was unknown (ADR 0053) is adopted by the next run instead of
  posted twice. The workflow puts each pull request in one `concurrency`
  group, so two pushes do not race to create the same comment.

## The command and its two jobs

`er review --pr <n>` reviews and `er review --pr <n> --post` posts; both print
the result, as JSON with `--json`. They run in two jobs on two fresh runners
(ADR 0137 says why one job is not enough). The review job checks out
`pull_request.head.sha`, never the merge commit, since line comments are
anchored to the head's line numbers, and uploads its storage root as an
artifact. The post job checks out the same sha, downloads that artifact as its
`ER_STORAGE_ROOT`, and posts. `--post` does not re-run the review: it reads the
workflow record, triage and graded findings the review already wrote, so the
PR bot adds no stored format. The artifact was written next to agents that
read hostile text, so the post job treats it as untrusted data: it parses it
and runs nothing from it, no hook, path or config. The checkout it runs `git`
in is its own.

The CLI and the two-job workflow are built. The artifact holds only the
storage root's `repos/`, so no `config.toml` or `agents.toml` crosses from the
review job to the post job.

- **Exit codes.** 0 when the review finished with no Important Confirmed
  finding, 1 when it has one, 2 on any error, an incomplete review included.
  The code comes from sidecars an agent could write, so it is a signal for
  the log and never a merge gate. The post job runs even when the review job
  failed: with no stored review it posts the incomplete summary, says that no
  review was recorded, and exits 2.
- **Fail before an agent starts.** The review refuses when no installed agent
  CLI backs the Fast and Standard models, and, in CI, when a known CLI's
  key (`ANTHROPIC_API_KEY` for `claude`, for one) is unset, since a fresh
  runner has no stored login to fall back on. It refuses when the checkout's
  git config stores a credential, and in CI when it holds a GitHub token
  (ADR 0137). The macOS and Windows hosted runners set a system credential
  helper, so the review refuses them: run it on a Linux runner.
- **Line comments go out as one review.** New line comments are submitted
  together as one `COMMENT` review on the head commit, so a push notifies
  once. The post refuses before any write when the checkout's HEAD is not
  the pull request's head. GitHub refuses a whole review over one bad range,
  so a finding that spans two hunks is posted on its first line, and a refused
  review still leaves the summary updated, with a line saying the comments are
  missing, before the job fails.
- **A second comment with a finding's key is deleted.** When the bot's own
  comments carry the same marker twice (two runs that raced, or an adopted
  create beside a retried one), the oldest is kept and edited and the others
  are deleted; the same holds for a second summary comment. The oldest is the
  one a reply is most likely to sit under.
- **The summary says what the review lacked.** It names a Deep request run as
  Standard, a finder lens that failed, a triage that skipped the change, and
  an incomplete review. A body longer than a GitHub comment allows is cut with
  a note, so a long finding cannot fail a post halfway.

## Consequences

- `plan_posts` takes no Confidence and makes a line comment for any in-diff
  finding it is given. The Gate is the caller's: it passes only Confirmed,
  Important findings, and puts the Nit and Pre-existing counts in
  `SummaryInput`.

## Agent text printed to CI output is flattened to one line (2026-12-27)

Added with the quality pass (2026-12-27).

The text report `er review --pr` prints to the job's standard output carries finding titles, paths and proposal notes that came from agent output. A CI runner reads any output line that starts with `::` as a workflow command, which can raise annotations on any file, mask values or stop the runner reading commands at all, and an agent steered by the pull request it reviews could write such a line into a title. So every agent-sourced field in the text report is flattened to one line before it is printed: control characters and the Unicode line and paragraph separators become spaces. Every report line starts with fixed text er writes, so no agent field can start a line.

The JSON report keeps the fields as written, because a JSON string cannot start an output line. A title that really holds a line break reads as one line in the job log; the text report is for people reading the log, and nothing parses it.

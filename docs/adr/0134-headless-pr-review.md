# A headless PR review runs the default flow in CI and posts only Confirmed findings

_Area: agents-jobs._

The **PR bot** reviews every push to a pull request from a GitHub Actions job,
with no person at the keyboard, and posts what it found as comments on that
pull request. The job runs code the pull request's author wrote and agents
that read text the author wrote, so the author is assumed to be hostile, and
nobody is there to answer a prompt. ADR 0137 records how the GitHub token is
kept from the agents; this record covers what runs and what posts.

Built: the Deep cap, the arbiter rule, the Confirmed and Important filter and
the re-push listing, in `er review --pr` (ER-140b, ER-141b) over the pure
posting plan in `crates/er-core/src/pr_bot_post.rs`. Not yet built: the
workflow, which ER-142 adds.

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
  output into the next, and a pull request from a fork could write into a
  cache that a later run trusts.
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

## The command and its two steps

`er review --pr <n>` is the review step and `er review --pr <n> --post` is the
post step; both print the result, as JSON with `--json`. The post step does not
re-run the review: it reads the review the first step stored in the job's
storage root, so both steps run with the same `ER_STORAGE_ROOT` and checkout.
It reads no record of its own: the workflow record, triage and the graded
findings are the sidecars the review already writes, so the PR bot adds no
stored format.

- **Exit codes.** 0 when the review finished with no Important Confirmed
  finding, 1 when it has one, 2 on any error, an incomplete review included.
  A job fails on 1 only if the workflow chooses to; the post step still runs
  after a failed review step and posts the incomplete summary.
- **Fail before an agent starts.** The review step refuses when no installed
  agent CLI backs the Fast and Standard models, and, on Actions, when a known
  CLI's key (`ANTHROPIC_API_KEY` for `claude`, for one) is unset, since a fresh
  runner has no stored login to fall back on. It also refuses on Actions when
  the step holds a GitHub token, which ADR 0137 keeps out of it.
- **Line comments go out as one review.** New line comments are submitted
  together as one `COMMENT` review on the head commit, so a push notifies once,
  and the post step refuses when the checkout's HEAD is not the pull request's
  head, since the line numbers are the reviewed commit's.
- **A second comment with a finding's key is deleted.** When the bot's own
  comments carry the same marker twice (two runs that raced, or an adopted
  create beside a retried one), the oldest is kept and edited and the others are
  deleted; the same holds for a second summary comment. The oldest is the one a
  reply is most likely to sit under.

## Consequences

- `plan_posts` takes no Confidence and makes a line comment for any in-diff
  finding it is given. The Gate is the caller's: it passes only Confirmed,
  Important findings, and puts the Nit and Pre-existing counts in
  `SummaryInput`.

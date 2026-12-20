# A headless PR review runs the default flow in CI and posts only Confirmed findings

_Area: agents-jobs._

The **PR bot** reviews every push to a pull request from a GitHub Actions job,
with no person at the keyboard, and posts what it found as comments on that
pull request. The job runs code the pull request's author wrote and agents
that read text the author wrote, so the author is assumed to be hostile, and
nobody is there to answer a prompt. ADR 0137 records how the GitHub token is
kept from the agents; this record covers what runs and what posts.

Not yet built at this ADR: the Deep cap, the arbiter rule, the Confirmed and
Important filter, the workflow and the re-push listing. ER-140b, ER-141b and
ER-142 implement them. What exists is the pure posting plan,
`crates/er-core/src/pr_bot_post.rs`.

## Decisions

- **The default review flow, capped at Standard.** The job runs the review
  flow of ADR 0044: triage picks a Depth and lenses, the finders run, the
  arbiter grades them. Deep is not to run headlessly. It needs a cost
  confirmation and an explicit acceptance of its result, and in CI nobody can
  give either; answering them automatically would remove the two checks that
  make Deep safe to run. When triage picks Deep the job is to run Standard and
  say so in the summary.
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
- **Only Confirmed findings post.** In CI the Gate is to be fixed at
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

## Consequences

- `plan_posts` takes no Confidence and makes a line comment for any in-diff
  finding it is given. The Gate is the caller's: it passes only Confirmed,
  Important findings, and puts the Nit and Pre-existing counts in
  `SummaryInput`.

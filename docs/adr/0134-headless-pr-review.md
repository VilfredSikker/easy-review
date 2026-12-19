# A headless PR review runs the default flow in CI, and only er holds the GitHub token

_Area: agents-jobs._

The **PR bot** reviews every push to a pull request from a GitHub Actions job,
with no person at the keyboard, and posts what it found as comments on that
pull request. The job runs code the pull request's author wrote and agents
that read text the author wrote, so the author is assumed to be hostile. Every
choice below follows from that, or from there being nobody to answer a prompt.

## Decisions

- **The default review flow, capped at Standard.** The job runs the review
  flow of ADR 0044: triage picks a Depth and lenses, the finders run, the
  arbiter grades them. Deep is never run headlessly. It needs a cost
  confirmation and an explicit acceptance of its result, and in CI nobody can
  give either, so answering them automatically would remove the two checks
  that make Deep safe to run. When triage picks Deep the job runs Standard,
  and the summary says so.
- **The storage root is a fresh directory per job.** `ER_STORAGE_ROOT` (ADR
  0003) points into the runner's temporary directory, so the job starts with
  no sidecars and leaves none behind. The job keeps no state between runs:
  what a re-run needs to know is read back from the pull request (below), not
  from a cached bucket. A cache would carry one run's output into the next,
  and a pull request from a fork could write into the cache that a later run
  trusts.
- **The agent CLI authenticates with an API key held as an Actions secret.**
  The provider's key (for example `ANTHROPIC_API_KEY`) is a repository or
  organisation secret, passed only to the review step's environment. The agent
  needs its own key and can read it; nothing else secret is handed to it.
  GitHub does not give secrets to `pull_request` runs from forks, so a fork's
  pull request is skipped with a notice. The workflow never uses
  `pull_request_target` to run agents, because that hands secrets to a run
  over the fork's code.
- **Cost is bounded by the things already in the flow.** No Deep, the
  per-agent timeout (`ai_hub.agent_timeout_secs`), the agent slot caps of ADR
  0021, and the workflow job's own `timeout-minutes`. `er` keeps no token or
  money budget of its own: the agent CLIs do not report spend in one form, and
  a spend limit set on the API key at the provider is the cap that holds even
  when `er` is wrong.
- **Only Confirmed findings post.** In CI the Gate is fixed at Confirmed, the
  most trusted level, rather than following the review as it does in a view:
  a public comment pings people and is not taken back cheaply, and nobody is
  there to lower the Gate by hand. A Confirmed finding marked Important posts
  as a line comment when its lines are in the diff, and in the summary's list
  of findings outside the diff otherwise. Nits and Pre-existing findings are
  counted in the summary and get no line comment. Tentative, Informational and
  Dropped findings never post. If the arbiter stage did not finish, no line
  comment posts and the summary says the review is incomplete.
- **A re-push updates comments instead of adding them.** Each line comment
  ends with a marker, `<!-- er-finding:v1:<key> -->`, where the key is the
  finding's no-repeat key (file and title), and the summary comment carries
  its own marker. A run lists the pull request's comments, matches them to
  this run's findings by key, edits a comment whose text changed, leaves an
  identical one alone, creates the rest, and lists a finding no longer raised
  in the summary rather than deleting its comment, so a reply under it is
  kept. The summary is one comment edited in place. Because the next run reads
  GitHub rather than a record of its own, a create whose outcome was unknown
  (ADR 0053) is adopted by the next run instead of posted twice. The workflow
  puts each pull request in one `concurrency` group, so two pushes do not race
  to create the same comment.

## The GitHub token never reaches an agent

A prompt-injected agent that holds a token with `pull-requests: write` can
post as the bot, approve, or push. So:

- **Agents are spawned without GitHub tokens, by default.** Every agent spawn
  removes `GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`,
  `GITHUB_ENTERPRISE_TOKEN` and the Actions runtime tokens from the child's
  environment (`crates/er-agent/src/provider.rs`). Stripping is the default of
  `ProviderSpec::new`, so a new spawn path strips without being told to; only
  a spawn whose purpose is the user's own command, such as a configured shell
  command, opts out. Locally this also holds: an agent that runs `gh` uses the
  login `gh` stored, not a token exported in the shell.
- **The checkout's stored credential is removed.** `actions/checkout`
  persists the token in `.git/config` as
  `http.https://github.com/.extraheader`, where an agent reading the repository
  would find it. The action checks out with `persist-credentials: false`, and
  the CLI refuses to start a headless review while such a header is set in the
  repository's config. It refuses rather than deleting it, because `er` does
  not rewrite a repository's git config.
- **Posting is a separate step from reviewing.** The review step has no
  GitHub token in its environment at all; a later step, which starts no agent,
  runs `er` with the token to post. Stripping a child's environment is not
  enough on its own when the parent holds the token: a process can read the
  starting environment of another process of the same user, its parent
  included, from `/proc/<pid>/environ`. Only `er` posts, and only from the
  step that runs no agent.
- **Only the bot's own comments count as existing.** A comment is matched to
  a finding only when its author is the bot's login and its last line is a
  well-formed marker. The marker is text anyone can write: with the marker
  alone, the pull request's author could plant a comment carrying a finding's
  key, and the bot would then treat that finding as already posted and stay
  silent about it. The login is an input to the action, defaulting to
  `github-actions[bot]`, because the Actions token cannot read `/user` to
  learn its own name.
- **Agent-written text has its @mentions neutralised.** A finding's title and
  body come from an agent that read the author's text, so a mention in them
  could ping any user or team on the agent's say-so. Before posting, `er`
  breaks every `@name` so GitHub renders it as plain text. The marker is
  written by `er` after the agent's text, and only the last line is read as a
  marker, so a marker inside a finding's body is never taken for one.

## Consequences

- A user who authenticates `gh` only through `GH_TOKEN` in the shell, with no
  stored `gh` login, finds that an agent's own `gh` calls (a remote pull
  request's `gh pr diff`, for one) are no longer authenticated. They log `gh`
  in once, or configure the step as a shell command, which keeps the token.
- The posting rules are pure and live in er-core (`crates/er-core/src/pr_bot_post.rs`); the
  listing, the author filter and the posting are the caller's.

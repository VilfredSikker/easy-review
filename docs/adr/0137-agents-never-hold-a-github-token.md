# An agent never holds a GitHub token, and only er posts

_Area: agents-jobs._

The PR bot (ADR 0134) runs agents over a pull request whose author may be
hostile. A prompt-injected agent that holds a token with `pull-requests:
write` can post as the bot, approve, or push, so no agent may hold one.

Built: the environment stripping, the credential and token checks, the author
filter, mention neutralisation, and the split of `er review --pr` (review)
from `er review --pr --post` (post, starting no agent), and the two-job
workflow (`action.yml`, ER-142).

## Decisions

- **Every agent spawn strips GitHub tokens, by default.** The child's
  environment loses `GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`,
  `GITHUB_ENTERPRISE_TOKEN` and the Actions runtime tokens
  (one list, in `crates/er-core/src/pr_bot.rs`, which
  `crates/er-agent/src/provider.rs` strips). Stripping is what `ProviderSpec::new`
  gives and the flag is private, so a spawn path added later strips without
  being told to. Only a spawn whose purpose is the user's own command, the
  configured shell command, opts out. A token set in a stripping spec's own
  env is dropped as well, and debug builds assert that nobody does it. The
  list is by name: a token under any other name is not stripped, and that
  includes an action input, which GitHub delivers as `INPUT_<NAME>`, so the
  review step is never given the token as an input.
- **A stored credential is refused.** `actions/checkout` saves the token in
  git config as an `http.<url>.extraheader`, from v6 through an `includeIf`
  file, where an agent reading the repository would find it. The action is to
  check out with `persist-credentials: false`, and `er review` refuses to
  start while any config git reads for the checkout (every scope, includes,
  worktree config and `GIT_CONFIG_*` from the environment) holds an
  extraheader, a URL with credentials in any key or value, or a GitHub
  token. In CI (`GITHUB_ACTIONS` or `CI` set to `true`, in any case, or
  `1`) it also refuses a credential helper, `core.askPass` and an `http`
  cookie file. It refuses rather than deletes, because `er` does not rewrite
  git config, and its message names the key, with any subsection holding a
  URL redacted, never the value.
- **The review job holds no token.** In CI `er review` refuses to start when
  a token variable from the list above, `GIT_ASKPASS` or `SSH_ASKPASS` is
  set, or when any variable's value holds a word of 20 or more characters
  starting with a GitHub token prefix (`ghp_`, `ghs_`, `github_pat_` and the
  rest), which catches a token under another name. The message names the
  variable, never the value.
- **Posting runs in a separate job, on a fresh runner.** Separate steps of one
  job are not separate enough. An agent runs as the job's user, so it can
  leave a process behind that reads the post step's environment from
  `/proc/<pid>/environ`, write `$GITHUB_ENV` or `$GITHUB_PATH` to plant an
  `LD_PRELOAD` or a fake `git`, `gh` or `er`, or set `core.fsmonitor` or
  `core.hooksPath` in the checkout for the post step's `git` to run. A second
  job starts from a clean runner, checks out the head sha afresh, and takes
  only the review's storage as an artifact, which `--post` reads as data and
  never executes. It installs `er` itself rather than taking a binary from
  the review job, and nothing that job wrote is cached for it to restore.
- **Only the bot's own comments count as existing.** A comment matches a
  finding only when its author is the bot's login and its last line is a
  well-formed marker. Anyone can write the marker: with the marker alone, the
  pull request's author could plant a comment carrying a finding's key, and
  the bot would treat that finding as already posted and say nothing about
  it. The login is an input to the action, defaulting to
  `github-actions[bot]`, because the Actions token cannot read `/user`.
- **Agent-written text has its @mentions neutralised.** A finding's title and
  body come from an agent that read the author's text, so a mention in them
  could ping any user or team on the agent's say-so. Before posting, `er`
  turns the HTML entity forms of `@` (`&#64;`, `&#x40;`, `&commat;`, in any
  case and with leading zeros) into `@`, then puts a zero-width joiner after
  every `@` not preceded by a letter or digit, so an entity after it
  (`@&#111;ctocat`) cannot rebuild a mention. Code spans and fenced code
  keep their text, since `"$@"` and `@{u}` must survive; there an `@` or
  entity form gets the joiner only when it does not follow a letter or digit
  and a letter, digit or `&` follows, so a block GitHub does not read as code
  still pings no one. On both paths a letter or digit that ends what may be
  an entity reference written without its `;` (`&nbsp@`, `&#32@`) does not
  count, since GitHub's HTML parser decodes some of those, and not into a
  letter or digit. `er` keeps no list of the names: any two letters or more
  after `&`, or anything after `&#`, is taken for one, at the cost of a joiner
  in text that is not. A single letter never names one, so `AT&T@x` is left
  as it is. The marker is
  written by `er` after the agent's text and only the last line is read as
  a marker, so a marker inside a finding's body is never taken for one.

## Consequences

- Only mentions are neutralised. `#N` cross-references and links in an
  agent's text are posted as given, so a finding can link to another issue or
  page.
- The marker check trusts the bot's login, and every workflow in the
  repository that posts with the default token posts as `github-actions[bot]`.
  A `pull_request_target` workflow elsewhere in the repository that echoes
  author text into a comment could plant a marker as the bot. A dedicated
  GitHub App identity for the PR bot would close that.

- Locally, stripping protects nothing that `gh` has stored: an agent that
  runs `gh`, or `git` through `gh`'s credential helper, still uses the login
  `gh auth login` saved. The strip applies locally too because it is one
  default, so no CI path can forget to ask for it.
- Something that authenticates only through an exported `GH_TOKEN` loses it:
  a custom provider such as a Copilot CLI that reads `GH_TOKEN`, and a
  provider's models command. The fix is the tool's own stored login, for `gh`
  `gh auth login`.
- The remote tab commands (Questions, Notes, Summary) no longer ask the agent
  to run `gh pr diff`: `er` writes the prepared diff into the bucket before
  the spawn, as it does for the review flow.

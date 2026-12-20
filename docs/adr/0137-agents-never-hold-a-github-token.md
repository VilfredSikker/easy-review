# An agent never holds a GitHub token, and only er posts

_Area: agents-jobs._

The PR bot (ADR 0134) runs agents over a pull request whose author may be
hostile. A prompt-injected agent that holds a token with `pull-requests:
write` can post as the bot, approve, or push, so no agent may hold one.

Built: the environment stripping, the checkout check, the author filter and
mention neutralisation, and the split of `er review --pr` (review) from
`er review --pr --post` (post, starting no agent), and the workflow that runs
the two as separate jobs (`action.yml`, ER-142).

## Decisions

- **Every agent spawn strips GitHub tokens, by default.** The child's
  environment loses `GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`,
  `GITHUB_ENTERPRISE_TOKEN` and the Actions runtime tokens
  (`crates/er-agent/src/provider.rs`). Stripping is what `ProviderSpec::new`
  gives and the flag is private, so a spawn path added later strips without
  being told to. Only a spawn whose purpose is the user's own command, the
  configured shell command, opts out. A token set in a stripping spec's own
  env is dropped as well, and debug builds assert that nobody does it. The
  list is by name: a token under any other name is not stripped, and that
  includes an action input, which GitHub delivers as `INPUT_<NAME>`, so the
  review step is never given the token as an input.
- **The checkout's stored credential is refused.** `actions/checkout` saves
  the token in `.git/config` as `http.https://github.com/.extraheader`, where
  an agent reading the repository would find it. The action is to check out
  with `persist-credentials: false`, and `er review` refuses to start a
  headless review while such a header is set in the repository's local config. It refuses rather than deletes it,
  because `er` does not rewrite a repository's git config.
- **Posting is a separate job from reviewing.** The review job has no
  GitHub token in its environment at all (on Actions `er review` refuses to
  start when it finds one) and only `contents: read`, and a later job, which
  starts no agent, runs `er` with the token to post. Stripping a child's
  environment is not enough when its parent holds the token: a process can
  read the starting environment of another process of the same user, its
  parent included, from `/proc/<pid>/environ`. A later step of the same job is
  not enough either: a process an agent leaves running outlives its step and
  reads the post step's environment the same way, so the post runs on a fresh
  machine. The post job takes the stored review as data (an artifact) and
  installs `er` itself; it never runs a file the review job wrote.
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
  breaks every `@name` so GitHub renders it as plain text, by putting a
  zero-width joiner after the `@`. The marker is
  written by `er` after the agent's text and only the last line is read as a
  marker, so a marker inside a finding's body is never taken for one.

## Consequences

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

# A summary pushed to the pull request body is refused when it holds a secret or a home path

_Area: agents-jobs._

_Amended by ADR 0204: the summary job's `Read` is limited to its checkout and staging folder, while its `Grep`, `Glob` and `cp` are not._

With `summary.push_to_pr` on, the summary job's `summary.md` replaces the pull request's description on GitHub, which may be public. The agent that writes it reads untrusted diff text, and its pre-approved `Read` was not limited to the checkout and the staging folder (ADR 0143) until ADR 0204. A diff that asks it to quote a credentials file or the GitHub CLI's hosts file in the summary would have er publish them under the reviewer's login.

## Decision

- **Replacing the description is the feature, and it stays opt-in.** The setting defaults off, and turning it on is the person's consent to overwrite the author's text.
- **er scans the summary before it calls GitHub, and refuses the push on a match.** It looks for the shapes of known secrets (a GitHub token prefix, an `sk-` API key, a Slack token, an AWS access key id, a PEM private key) and for the absolute path of the person's home directory. The job fails with what it found, and the summary stays in `summary.md` for the person to read.
- **It refuses rather than redacts.** A redacted body would still go out with whatever the scanner missed around the match; a refusal makes the person look at it.

## Consequences

- The scan is a backstop, not a boundary: a secret with no known shape gets through, and so does a home path written as `~`. The narrower `Read` of ADR 0204 cuts down what the agent can read, but it is not a boundary either, because the job's unscoped `Grep` and `Bash(cp *)` still reach files outside the checkout.
- A summary that names a path in the person's home directory for a good reason is not pushed until it is edited.

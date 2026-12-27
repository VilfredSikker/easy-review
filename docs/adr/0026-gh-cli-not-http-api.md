# GitHub access shells out to the `gh` CLI

_Area: git-github._

_Amended by ADR 0053: a GitHub comment is not a local artifact waiting to be sent._

_Amended by ADR 0117: a rate limit now holds background calls until it resets, and the desktop tells the user._

_Amended by ADR 0119: list views ask hand-written GraphQL queries for a summary, and those queries report their cost._

_Amended by ADR 0170: the desktop backend fetches a private PR-description image with the `gh` token and hands it to the page as data._

Every GitHub operation — resolving a PR URL, checking out a PR branch, pulling review comments, pushing local comments back, replying, deleting — spawns `gh` from `crates/er-github/src/runner.rs`. No crate has a GitHub HTTP client or a GitHub token, in config or in code. Reusing the authentication the user already configured with `gh auth login` deletes a whole subsystem: nothing to store, scope, refresh, or leak, and no re-auth UI to build. `gh` stays optional for the tool as a whole; PR features are the only thing that needs it, and they fail with an explicit "run `gh auth login`" rather than a 401.

## Considered Options

A REST or GraphQL client with a stored PAT or an OAuth device flow would give typed responses, real pagination, and rate-limit headers the app can read. Rejected: it moves credential handling into a tool whose appeal is being one binary that needs no setup, and it means maintaining a second copy of GitHub's API surface next to a CLI users already have installed.

## Consequences

- Rate limits arrive opaquely, so call volume has to be gated inside `er` itself — the desktop's GitHub polling loops carry their own TTLs for exactly this reason. A new periodic `gh` call is not free. When a call does hit the limit, the runner holds background calls until the reset and the desktop says so once (ADR 0117); `er` still does not read the remaining budget before it runs out.
- One exception: images in a PR description. Attachments of a private repo sit behind the viewer's GitHub session, so the desktop's `fetch_github_image` command (`crates/er-desktop/src/github_image.rs`) reads the token with `gh auth token` on each request and fetches the bytes itself, returning a `data:` URL. The token is never stored and never reaches the webview; it is sent only to the attachment hosts that module's `route` allows, and ureq's default redirect policy drops it on the hop to the signed CDN URL. The in-process client was picked over `gh api <url>` so the response can be read with a size cap and refused unless it is an image; moving to `gh api` is how to retire the exception.
- The CLI is not portable to web or mobile. A future hosted front end can share er-service and the crates below it only up to the GitHub boundary, where it needs its own adapter behind the same interface.

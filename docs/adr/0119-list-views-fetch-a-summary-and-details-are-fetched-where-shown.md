# List views fetch a summary, and details are fetched where they are shown

_Area: git-github._

_Amends ADR 0026._

The sidebar's PR list, the inbox sweep and the PR tab's status card asked GitHub through `gh pr list --json` and `gh pr view --json`. Each `--json` field becomes whatever `gh`'s query builder writes for it: `latestReviews` asks for every review's body, `reviewRequests` for each team's organisation, `commits` for a hundred commits with a hundred authors each, `comments` for every comment's reactions, and `gh pr view` pages through every review and comment. The app read a few scalars and logins out of that. The inbox then ran `gh pr checks` once per authored PR, two GraphQL calls each, to learn one word per PR.

Now a list view asks a hand-written `gh api graphql` query for what it reads and nothing else, and a PR's details are fetched only by the view that shows them. The sidebar's open and closed lists and the single-PR refresh share one field set (`crates/er-github/src/lookup.rs`), paged by cursor. The inbox asks for each authored PR's `statusCheckRollup { state }` in one aliased query per repository (`crates/er-github/src/checks.rs`), and runs `gh pr checks` only for a PR that has just turned red, to name the failing checks. The status card keeps its details but asks for counts where it showed counts: `commits` and `comments` by `totalCount`, the last five comments, and the last hundred reviews, where `gh` read them all (`crates/er-github/src/overview.rs`). Every hand-written query also asks for `rateLimit { cost remaining resetAt }`, and the answer is logged as `[gh-cost]`, so a query's real price is read, not guessed.

## Choices that would surprise a reader

- **Small `first:` sizes do not make a query cheap.** GitHub's documented formula counts, for each connection, one request per parent node, sums them, divides by 100 and rounds, with a minimum of one point. A connection's own `first:` multiplies only the connections nested inside it. A page of 100 PRs with three nested connections costs about three points whether each asks for 10 nodes or 100. So the sizes here are generous bounds (GitHub allows ten assignees; 25 requested reviewers and 50 latest reviews are bounds a PR rarely reaches, and a PR past them loses the names beyond the bound), and what is trimmed is the number of nested connections and of calls. The tests compute each query's cost from its text and pin an upper bound; `crates/er-github/src/query_cost.rs` holds the formula.
- **The budget goes on calls, not on fat queries.** Read against the formula, no single query here costs more than a few points. What spends the budget is how often calls run: an hour is 5,000 points, so it takes thousands of calls. Cutting a sweep from one call per PR to one per repository matters more than any field.
- **The order matches `gh pr list`'s.** The list asks `orderBy: CREATED_AT DESC`, as `gh` did, so the 200-PR open window and the 50-PR closed window keep the PRs they kept before.
- **No generic `--json` escape hatch.** The port's `pr_view_json` and `pr_list_json`, which took a caller's field string, are gone. A field a list needs is added to the one field set and to the test that pins it, where the cost check sees it.
- **The comment tick reuses a PR diff while the head stands still.** The tick passes the head commit the PR cache holds, and a diff `gh` served at that head is kept for the next tick; a new head, an unknown head or a local checkout reads it again. The tick still reads the comments every time, since comments arrive without a push.
- **The PR-list sweep fetches two remotes at a time.** One thread per remote put nine `gh` processes on GitHub at once, which is how a client meets the secondary limit; two keep a sweep short without that burst.
- **The failing check names still come from `gh pr checks`.** The rollup gives a state, not names. A PR that has just turned red costs one more call, once; a PR that stays red keeps the names it had.

## Considered Options

Keeping `gh pr list` and dropping fields was the smaller change, but `gh` writes its own selection per field, so the app could not ask for a login without a name, an ID and a body beside it, nor learn what a call cost.

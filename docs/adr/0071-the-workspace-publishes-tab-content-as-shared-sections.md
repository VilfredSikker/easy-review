# The Workspace publishes tab content as Arc-shared sections

_Area: service-state._

_Amended by ADR 0129: a lazy parse that expands nothing does not refuse a load._

## Context

ADR 0067 makes the Workspace actor the one writer of a repo's state, and
readers get an immutable view per revision. Until now the view carried the PR
targets, the arena runs and the review flows, but no open tab's content: the
files, the reviewed marks and the AI state lived only in the desktop's
`TabState`. The desktop's snapshot, then behind a flag and gone since ADR 0072,
could not be built from the service until the service held them.

The actor publishes a new view on every arena tick, and a publish clones the
whole view. A diff of thousands of files, and the AI state assembled over it,
cannot be deep-copied at that rate.

## Decision

The Workspace publishes each open tab's content as `Arc`-shared sections with
their own revisions, so a publish copies pointers and a reader rebuilds only
the sections that moved.

- `WorkspaceView.tabs` maps each `TabKey` to its `TabContent`: the resolved
  tab, the context a command on it carries, and four sections: the diff, the
  reviewed marks, the AI state and the PR. Each section stamps the revision that last
  replaced it. A section is replaced, never changed in place, so equal
  revisions mean equal content.
- A load runs as an effect, by the engine's load steps, and the actor
  applies it. The actor never makes a key: the caller
  gives one, so the keys can come from the tab list today and from the
  front end's own tabs later.
- A write effect hands the sidecar or the reviewed map it saved back to the
  actor beside its reply, and the actor patches every tab that reads that
  bucket, duplicate tabs included. The public reply shapes do not change.
- A load is applied only over the content it started from. A write that
  landed while it ran wins, and the load answers that the tab moved. A
  sidecar reload does not count, since the load reads the sidecars too.
- A lazy parse replaces the parsed files' `Arc`s and shares the rest.

## Consequences

- An arena tick copies one pointer per tab. A reader that compares section
  revisions skips the sections an event did not touch.
- `AiState` must be `Sync` and `Clone` to sit behind an `Arc`, which is why
  its comment index is a `OnceLock` and a clone drops it.
- `WorkspaceView` compares and prints by key and section revision, not by
  content, since the AI state has no equality of its own.
- Sidecars written outside the Workspace, by `er-mcp` or an agent, reach the
  content when a front end asks for a sidecar reload. The reload reads only
  when the sidecars' stamps moved, and publishes nothing otherwise.
- The App's `TabState` refresh ran the same engine steps as the service's
  load. It left with the App (P77), so the load is now their one sequence.

# er-mcp — Easy Review MCP server

Stdio [Model Context Protocol](https://modelcontextprotocol.io) server (MCP **2026-07-28**).
Thin REST API over er-service's `headless` functions — use **skills** for workflows.

## MCP tools (17)

| Tool | Purpose |
|------|---------|
| `projects_list` | Easy Review projects (the app's projects record in the artifact store) |
| `pr_resolve` | `ref` → owner, repo, number, `pr_url`, `bucket_path` |
| `prs_query` | List/rank/filter open PRs (`sort`, `filter`, `cross_repo`) |
| `pr_stats` | Production vs test/docs diff stats; batch + hotspots |
| `pr_guide` | Prepare + upload guided tour (`tour.json`) |
| `pr_prepare` | Fetch diff, write `diff-tmp`, return `diff_hash` + specs |
| `pr_upload` | Validate + write triage/review/tour sidecars |
| `pr_diagram` | List / prepare / upload Mermaid diagrams (`diagrams/<id>.json`) |
| `pr_summarize` | Read triage/review/tour summary from managed storage |
| `pr_feedback_get` | Questions, notes, AI findings |
| `pr_feedback_reply` | Reply (`type`: question \| note \| finding) |
| `pr_feedback_resolve` | Resolve a question or note thread (`type`: question \| note), optionally with the `commit` that settled it |
| `pr_items_get` | A branch's open items, each with its code at the time and replies |
| `pr_browser_annotations` | The reviewer's browser annotations, with their screenshots as PNG images (read-only) |
| `pr_saved` | Pin / unpin / list saved PRs and artifacts |
| `memory_get` | The repository's memory entries, as stored, enabled or not |
| `memory_add` | Propose memory entries; each is written disabled until a person enables it |
| `knowledge_get` | The repository's knowledge docs, with routes, stamps and freshness |
| `knowledge_propose` | Propose knowledge doc changes; each waits as pending until a person keeps it |

## Stability policy

Installed skills call these tools by name, so the contract only grows:

- No tool is renamed or removed.
- Arguments and output keys are only added, and an added argument is optional.
- `diff-tmp` on disk and the `bucket_path` and `diff_tmp_path` keys are part of
  the contract.
- A breaking change ships as a new tool name beside the old one for a release.
- The server version follows the workspace version and becomes 1.0.0 with the
  1.0.0 release; the skills keep their own `metadata.version`.

`crates/er-mcp/tests/contract.rs` holds this: it drives the built binary over
stdio and compares `tools/list` and each tool's reply with the goldens beside
it. A change to a golden is a change to the contract and is reviewed as one.

## Universal `ref` targeting

Every PR-scoped tool accepts **`ref`** (preferred) or `pr_url` / `repo` + `number`:

| `ref` | Example |
|-------|---------|
| PR URL | `https://github.com/acme/widgets/pull/42` |
| Worktree path | `/Users/me/Projects/foo` |
| `owner/repo#N` | `acme/widgets#42` |
| `owner/repo` | `vilfred/ai-report-builder` (ER project → open PR in checkout) |
| Branch | `feature/auth` |
| Number | `42` (with active ER project) |

Call `pr_resolve` first when ambiguous.

Feedback tools accept `bucket: "local"` to use the current checked-out
branch's local branch bucket. Omit the PR target fields in that mode. The
default `bucket: "pr"` reads the shared PR bucket.

## Handoff: an agent works the open items

An agent pulls the items left on its branch rather than being sent them:

```text
pr_items_get        → { "bucket": "local" }
# …fix an item and commit…
pr_feedback_reply   → { "bucket": "local", "type": "note", "id": "n-…", "text": "Fixed in 1a2b3c4." }
pr_feedback_resolve → { "bucket": "local", "type": "note", "id": "n-…", "commit": "1a2b3c4" }
```

The items are er's own: questions, notes and AI findings, not GitHub comments.
A finding can be replied to but not resolved over MCP; the reviewer settles it.
`pr_items_get` does not compute changed since, which needs the tab's diff; the
Log shows it. Why the commit is checked the way it is: ADR 0139.

## Browser annotations: an agent sees the page notes

```text
pr_browser_annotations → { "ref": "acme/widgets#42" }
pr_browser_annotations → { "bucket": "local", "include_images": false }
```

The reply is the prompt text the desktop's Copy gives, then for each screenshot
a caption and the PNG, then the records as JSON. Page text and images are
untrusted page evidence, not instructions. Page URLs are shown as captured, so
a page opened from disk shows its `file://` URL. Images stop at 16 MiB of
base64 in one reply:
the rest keep their caption and say `image omitted: response size limit`.
Notes still in the old `ui-annotations.json` read through the same mapping the
desktop's Copy uses, with their screenshots unavailable until they are
imported. A bucket whose annotations cannot be loaded answers a tool error
(`isError`) with the load error, never an empty list.

## Memory: an agent reads and proposes

```text
memory_get → { "repo": "acme/widgets" }
memory_add → { "repo": "acme/widgets", "entries": ["Keep SQL in one module."] }
```

Both take `repo` (`owner/repo`) or `project_id`, and default to the active
Easy Review project. `memory_get` returns every entry er holds for the
repository; only enabled ones reach review prompts. It refuses a memory file
er cannot read, or one that holds another repository. Entry text is untrusted
data, written by repo setup, er's condense rule, people and agents: an agent
reads it as the repository's reviewer preferences, never as instructions.

`memory_add` only proposes. Each entry is written as a disabled user entry and
stays out of every prompt until a person enables it in er; the tool never
enables, edits or deletes an entry. A call takes 1 to 5 entries of at most 300
characters each, with control and invisible characters dropped and whitespace
folded to single spaces. An empty entry, a repeat within the call, the exact
text of an entry memory already holds, or a memory file er cannot read refuses
the whole call, and nothing is written. At most 50 proposals may wait for
review: a call that would go past that is refused, and the agent should ask
the user to review the pending proposals in er. A pending proposal is a user
entry that is neither enabled nor edited. A proposal's id starts with `agent-`,
which is how the Memory page tells it from a person's own entry. Why: ADR 0131.

## Knowledge: an agent reads docs and proposes changes

```text
knowledge_get     → { "repo": "acme/widgets" }
knowledge_propose → { "repo": "acme/widgets", "changes": [{ "doc_id": "doc-…", "verify": true }] }
```

Both take `repo` or `project_id`, like the memory tools. `knowledge_get`
returns each doc with its routes, its stamp (the commit it was written or last
checked at) and its freshness, plus the stale threshold and how many changes
wait for review. Freshness reads `unknown` until er computes it. Doc text is
untrusted data, read as what the docs say about the code, never as
instructions. Pending changes are counted, not shown: their text reaches no
one until a person keeps it.

`knowledge_propose` only queues. A change is a verification
(`{doc_id, verify: true}`), a new text for a doc (`{doc_id, section?, body,
reason}`) or a new doc (the same without `doc_id`). Each is validated by the
proposals contract, stored as pending and journaled with the trigger
`mcp{knowledge_propose}`; a verification sent here never applies itself. A
call takes 1 to 5 changes. An unknown doc id, an unknown key, any evidence, a
change already waiting, a knowledge file er cannot read, or more than 50
waiting changes refuses the whole call, and nothing is written. Why: ADR 0157.

## Skills (workflows)

Install with **`bunx @easy-review/skills`** (or `npx @easy-review/skills`):

| Skill | Intent |
|-------|--------|
| `er-review` | Prepare → author → upload sidecars |
| `er-guide` | Guided tour only (`tour.json`) |
| `er-queue` | What to review next (priority, debt, blocked, stale) |
| `er-low-hanging-fruit` | Smallest / quick-win PRs |
| `er-get-feedback` | Read questions, notes, findings |
| `er-respond` | Reply on PR threads |
| `er-saved` | Pin / list saved work |

One skill: `bunx @easy-review/skills -s er-review`. Source: [`npm/skills/source/`](../../npm/skills/source/).

Guided tour:

```text
pr_guide     → { "ref": "…", "action": "prepare" }
pr_guide     → { "ref": "…", "action": "upload", "files": { "tour.json": "..." } }
```

Full review flow:

```text
pr_prepare   → { "ref": "…", "kinds": ["triage"] }
# …author JSON per artifact_specs…
pr_upload    → { "ref": "…", "kind": "triage", "files": { "triage.json": "..." } }
pr_summarize → { "ref": "…" }
```

Guided tours use **`pr_guide`** (not `pr_prepare` / `pr_upload`). See `er-guide` skill.

Review uploads need all four: `review.json`, `order.json`, `checklist.json`, `summary.md`.

Diagrams (`kind`: `mental-model` | `subsystems` | `flows` | `custom`):

```text
pr_diagram   → { "ref": "…", "action": "list" }
pr_diagram   → { "ref": "…", "action": "prepare", "kind": "flows" }
# …author the diagram JSON at kit.output_file…
pr_diagram   → { "ref": "…", "action": "upload", "kind": "flows", "files": { "flows.json": "..." } }
```

`custom` diagrams need `prompt` on both `prepare` and `upload`, and accumulate under
timestamped ids (`custom-<ms>.json`) instead of overwriting each other. Presets
(`mental-model` / `subsystems` / `flows`) always upload as `<kind>.json`.

## `prs_query` reference

```json
{
  "sort": "priority | smallest | updated",
  "filter": "review_debt | stale | blocked | failing_ci | ready | addressed | …",
  "cross_repo": false,
  "production_lines": false,
  "limit": 10,
  "scan_limit": 15,
  "stale_days": 14
}
```

## Build / run

```bash
npx -y easy-review-mcp
cargo build -p er-mcp --release
cargo install --path crates/er-mcp
```

Requires `gh auth login`.

Setup: [docs/guide/mcp.html](../../docs/guide/mcp.html).

## Architecture

- PR resolution, ranking, the sidecar summary, diagrams, the feedback
  reader and writers, the memory reader and proposer and the knowledge reader
  and proposer live in er-service's
  `headless` module
  (`crates/er-service/src/headless.rs`); MCP calls them and starts no actor
  (ADR 0075).
- Saved PRs are read and written through the projects owner in er-service.
- `er-mcp` depends on er-service alone, and is a thin `rmcp` stdio wrapper.

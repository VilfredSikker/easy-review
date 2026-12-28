# MCP and the skills at 1.0.0

## In plain terms

- **What changed.** `easy-review-mcp` and `@easy-review/skills` move to
  1.0.0 with the app. The MCP server now runs on the same review service as
  the terminal and desktop apps, and its tools keep their names, arguments
  and replies. The skills read the 1.0.0 storage folder.
- **What you need to do.** Update both packages with the app
  (`npx -y easy-review-mcp@1.0.0`, then `npx @easy-review/skills` to
  reinstall the skills). A 0.6 skill points at folders 1.0.0 no longer
  writes.

## The MCP contract is stable from 1.0.0

Installed skills call the tools by name, so from 1.0.0 the contract only
grows:

- No tool is renamed or removed.
- Arguments and output keys are only added, and an added argument is
  optional.
- `diff-tmp` on disk and the `bucket_path` and `diff_tmp_path` keys are part
  of the contract.
- A breaking change ships as a new tool name beside the old one for a
  release.
- The server reports the app's version, 1.0.0 with this release. Each skill
  keeps its own `metadata.version`.

The policy is in `crates/er-mcp/README.md`, and the contract tests compare
`tools/list` and each tool's reply with recorded goldens.

## The skills' storage path

1.0.0 keeps its data under a `v1` folder, so a 0.6 install's files are left
untouched and never half-read. The skills name that folder:

- PR storage: `~/Library/Application Support/easy-review/v1/repos/…/prs/pr-<N>/`
  on macOS, `~/.local/share/easy-review/v1/repos/…/prs/pr-<N>/` on Linux.
  The repo folder carries a short hash, so a skill takes the path from
  `pr_resolve`'s `bucket_path`.
- Projects: `app/projects.json` in the same `easy-review/v1` folder, read
  through `projects_list`. The pre-1.0 list
  (`~/Library/Application Support/er/projects.json` on macOS,
  `~/.config/er/projects.json` on Linux) is imported once, the first time
  1.0.0 reads the projects.

## For contributors

- The npm manifests are at 1.0.0, the launcher's platform pins included.
  Nothing is published until the release runs.
- `npm/skills`'s tests run one file at a time: each file rebuilds the bundled
  skills, and two at once raced on that folder.
- A test fails a skill, source or built copy, that names a pre-1.0 storage
  path.
- The desktop UI CI job runs `bun run check`, so a type error fails CI.

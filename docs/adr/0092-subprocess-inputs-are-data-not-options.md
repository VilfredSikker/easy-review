# Values passed to git and gh are data, never options, code or a visible secret

_Area: git-github._

`er` builds `git` and `gh` command lines from values it does not control: branch names and SHAs that came back from GitHub, review bodies the user typed, repository names, the user's auth token. Each of those can be turned into something else if it is passed carelessly: a dash-prefixed value parses as an option, a predictable path can be pre-created by another user, an argument is visible in the process list, and a token copied into an error ends up in a log. So every such value is shaped before it reaches a subprocess so that it can only ever be read as data.

## Choices that would surprise a reader

- A base branch name is qualified as `refs/heads/<name>` before `git fetch`, so it never starts with `-`; a name such as `--upload-pack=…` would otherwise parse as an option. The fetch then fails to resolve instead of injecting.
- A PR's base SHA from GitHub is accepted only if it is non-empty hex, so it can never parse as a git option.
- The clone fallback for a remote PR diff uses a random-named, `0700` temporary directory, never a fixed name. A predictable directory lets another local user create it first and plant `.git/config` (`core.sshCommand` with an ssh origin) for code execution on the fetch, or poison the diff; `0700` also keeps the clone unreadable to others.
- Every comment, reply, edit, review and pull request body goes to `gh` as a JSON payload in a `NamedTempFile` (`O_EXCL`, `0600`, deleted on drop) and `--input`, not as an argument: the body is user text, and the file cannot be raced through a symlink in a world-writable temp directory or read by another user.
- GraphQL string variables are passed with `-f` and only typed ones with `-F`; `-F` would coerce a numeric repository name into a number.
- `gh auth token` is read from stdout, which no error path copies, so a `GhError` never carries the token; only the caller that fetches bytes with it sees it.
- Base-branch detection clears inherited `GIT_DIR`, `GIT_WORK_TREE` and the other `GIT_*` location variables and sets `GIT_CEILING_DIRECTORIES`. Variables inherited from a git hook or another worktree would otherwise leak the parent repository's refs into the probe.

## Hub shell commands (2026-12-27)

The `test`, `lint`, `typecheck` and `security` hub actions run the person's template through `sh -c`, with `{base}`, `{branch}`, `{repo}` and `{output}` placeholders. A pull request tab's branch is the head ref its author chose, and git ref names allow `$`, `(`, `)`, backticks and `${IFS}`. er used to wrap each value in single quotes and paste it into the script. That held only while the placeholder sat outside quotes: a template that wrote `"{branch}"`, the natural way to quote a shell word, made the single quotes literal and ran whatever `$(...)` the branch name carried.

- **The values never enter the script text.** er runs `sh -c <script> er <base> <branch> <repo> <output>`, and each placeholder becomes a reference to its positional parameter, `$1` to `$4`. The shell expands a parameter as data, so nothing in a branch name can become code.
- **The reference is quoted for where the placeholder sits.** er follows the template's quoting as it substitutes: a bare placeholder becomes `"$2"`, one inside double quotes becomes `${2}`, and one inside single quotes closes them, inserts `"$2"` and reopens them. So `{branch}`, `"on {branch}"` and `'on {branch}'` each yield one word holding the value, unsplit and unglobbed.
- **The quote tracker knows single quotes, double quotes and backslash escapes, and nothing else.** A placeholder inside a here-document, or inside a nested `$(...)` with its own quotes, is read by the outer context. Such a template gets the wrong text, never a split word or injected code: inside `"$(echo '{branch}')"` the command sees the literal `${2}`.
- **A template's own `$1` to `$4` now hold er's values** instead of being empty. `docs/config-reference.md` says so, and that a placeholder may be written bare or inside either kind of quote.

# A single line comment carries a client id, kept per line

_Area: desktop-protocol._

The desktop's "post now" line comment reached the service with no client id, so the service made a new one for each send. After an unknown outcome a resend was a new comment, and it could post a second public copy. ADR 0205 fixed the same gap for the PR-level comment.

## Decision

`post_github_line_comment` carries `clientId`, `string | null`, which the desktop passes to the service unchanged. The service reconciles a resend with that id before it posts again (ADR 0053). The pending-review store keeps one id per PR and line: file, line range and side. A resend to the same line reuses the id, a comment on another line or PR takes a new one, and a landed post drops it.

The id is held per line, not per draft, because the line composer has no draft object: its text lives in the diff selection, which is cleared and rebuilt as the selection moves. Keying on the line means a body edited after a failure keeps the id, so an earlier post that did reach GitHub wins over the edit, as in ADR 0205.

## Consequences

- A different comment written on the same line after an unknown outcome counts as an edit of the first. If the first did reach GitHub, the service adopts it and the new text is not posted, and the answer does not say so: ADR 0205's adopted-edit consequence, and its follow-up, apply here too.
- The TUI does not send this command, so it is unaffected.

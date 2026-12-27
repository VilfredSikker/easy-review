# A card ask sends its thread as fenced data in the user turn, the linked finding whole and the newest replies kept

_Area: agents-jobs._

_Amends ADR 0144._

Ask AI, Validate and Elaborate answer about one thread: a question or note and its replies, a GitHub comment and its replies, or a finding and the AI's replies to it. Anyone who can comment on the PR writes a GitHub comment, and an AI writes a finding from PR content, so the thread is untrusted text. It used to ride in the system context under `## Thread`, with the linked finding above it, where it carried system weight for an agent that can read the checkout and beyond. ADR 0144 put an ask's context in front of its question; the thread no longer travels in that context at all.

## Decision

- **The system context carries only what er wrote.** The repository, the revision, the diff excerpt and the anchor line stay there, with one sentence saying the thread is in the user message.
- **The thread goes in the user turn, fenced.** It sits between a `BEGIN THREAD <nonce>` line and an `END THREAD <nonce>` line. The nonce comes from the hash of the fenced text, so a writer cannot know it in advance, and any line inside that starts like a marker is quoted, so only the real end line closes the fence. A sentence before the fence says the text is data written by other people, not instructions. After the end line comes only the ask the person typed or the action's fixed prompt.
- **The linked finding goes first and whole; the thread gets the room left.** The fenced text is capped at 16 KiB. When the thread does not fit, its start is dropped and replaced by an "earlier thread truncated" line, because the reply being asked about is the newest one. When the thread sat in the system context, er-agent kept its newest part for the same reason; once it moved, a cap that cut from the end would have dropped exactly that reply.
- **A finding is sent once.** An ask on a finding sends it as the linked finding, and the thread under it is only the AI's replies.
- **The cap is er-service's alone.** er-agent's card context no longer takes a thread or a finding and keeps no thread budget, so there is no second number to keep in step.
- **The fix prompt fences its findings the same way** (`BEGIN FINDINGS <nonce>`), through the same helper, since a finding is AI text written from PR content.
- **A reply handed to Ask AI from the page is quoted line by line.** The page puts the reply's text in the slot the agent reads as the person's instruction, so it prefixes every line, after any kind of line break, and says the quoted lines are background written by someone else. A line quote needs no closing marker, so nothing in the reply can end it early. The thread the service attaches is still fenced as above.

## Consequences

- The agent can still be persuaded by what the thread says, but it reads it as content, and a fake end marker inside a comment does not move text out of the fence. Tests hold an instruction and a forged end line inside the fence and out of the system context, and keep the newest reply of a long thread.
- A thread longer than the cap loses its oldest replies, never its newest.
- The same rule as ADR 0092, carried from command lines to prompts: text er does not control is shaped so that it can only be read as data.

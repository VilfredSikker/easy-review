# Card AI runs carry their deadline and end on the result line, and each one-click action has its own prompt

_Area: agents-jobs._

Card AI (Ask AI, Validate and Elaborate on a thread) runs one read-only agent and shows its reply in the thread. Two things about it look like accidents a reader would tidy: how the run decides it is finished, and why the one-click prompts are four near-identical texts instead of one. ADR 0144 decides how the prompt reaches the CLI; this record covers the run around it and the prompts it sends.

## Decision

### The run

- **The deadline is resolved when the run is planned and carried on the invocation.** The spawn is the only place that needs it, and resolving it there would read a config the caller may have changed since the run was queued.
- **A Claude run ends on its `result` line, not on exit.** er puts it on `--output-format stream-json`, the one format that marks the end of the answer before the process exits, so the reply lands while the CLI may still be shutting down. `--print` refuses stream-json without `--verbose`, so that is added with it. An output format the person configured is left alone, and that run waits for exit.
- **Whether a run is read as Claude's stream depends on the command as well as the output protocol,** so a custom command that merely passes a `stream-json` argument is not parsed as Claude's events.
- **Progress goes through a bounded channel drained on its own thread.** A slow or stalled sink fills the channel and then trips the provider timeout, rather than blocking the job forever or slowing the agent's output. A card has no log panel, so a card run's progress goes to the debug log.
- **A run the read-only policy refuses spawns nothing.** The plan carries the reason, and the thread shows a "Pending" reply that names it, the same shape as a run that timed out or failed to start.
- **Card AI draws from the background workload of the slot pool (ADR 0021).**

### The one-click prompts

- **A question is answered; a note is judged.** Ask AI on a question investigates and answers it. Ask AI on a note says whether the change it asks for is right and what it would touch, without making it: a note is an instruction for a coding agent, and making the change stays that agent's job once the note is sent.
- **Elaborate rewrites and does not answer.** A terse note written mid-review only makes sense next to its line, and the rewrite has to survive export and a reader who never saw that line. The note variant names the change and its outcome; the question variant names what is to be settled.
- **One-click prompts exist for the private stores only.** A GitHub comment is shared, so er offers no fixed prompt that would put words in a reply on it.
- **The pending reply records which action is running,** so the card can say "Elaborating" before the rewrite lands instead of guessing from the thread.
- **Every insert into or removal from the pending set moves its revision,** so no writer leaves the page on a stale "thinking" reply (ADR 0072).

## Consequences

- Someone who configures another output format for Claude waits for the process to exit before the reply shows.
- A new card action picks one of these prompt shapes or adds its own; it does not reuse a prompt written for another kind.

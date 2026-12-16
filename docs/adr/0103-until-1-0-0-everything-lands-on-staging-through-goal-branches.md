# Until 1.0.0 ships, everything lands on staging, and multi-PR work reaches it through a goal branch

_Area: tooling._

_Amends ADR 0101._

`release/v1.0.0` is retired, and `main` is far behind `staging`. So until 1.0.0 ships, every change targets `staging`, bug fixes included. A fix on `main` would need another sync PR into `staging`, and `staging` already has the code it would touch. 1.0.0 ships only when the engine drain (waves 2 to 5), the Feature Board's Review flow project and its Browser refactor project are all in `staging`. There is no date cut.

Work that spans many PRs, such as a drain wave or a Feature Board project, goes through one **goal branch** (`goal/<name>`). Its task PRs merge into the goal branch, and the goal branch merges into `staging` in one PR. The owner chose this over per-task PRs into `staging`, which ADR 0101 has the board do, so that the conflicts with a moving `staging` are resolved once per goal branch instead of in every task PR.

## Consequences

- CI does not run on PRs into `goal/**`, and the owner chose not to add it. A goal branch's PR into `staging` is opened on its first day and marked not to merge, like #938, so that every push to the goal branch runs CI.
- A Feature Board project's goal branch merges into `staging` once per phase, not once at the end. `staging` is merged into it after each drain wave lands, because the drain moves files that the projects also touch.
- No new code goes into er-engine. Browser rebuild work starts after wave 3 and writes into the crates the drain moves code to (ADR 0098).
- The coordinator merges task PRs into goal branches after review and the local gate. The owner merges each goal branch into `staging`, and `staging` into `main`.
- A board task is done when it is merged into `staging`. A macOS proof is done when the owner has also clicked through it on a Mac.
- When 1.0.0 ships, ADR 0027's routing applies again and this ADR stops being in force.

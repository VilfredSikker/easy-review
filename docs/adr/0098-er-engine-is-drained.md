# er-engine is drained and gains no new file

_Area: service-state._

_Amended by ADR 0102: prompts and agent runtime move to er-agent._

_Amends ADR 0067._

er-engine is not in the target crate graph: `architecture.json` places it in the Transitional layer, and its code moves to er-core, the adapters and er-service. Its guide used to say that anything a second front end could reuse belongs in the engine, which sent every piece of shared code into the crate being emptied. Since front ends reach shared code through er-service (ADR 0067), "reusable" no longer means "engine". So the engine takes no new file. Its `.rs` files are a committed list, `er-engine-files.txt`, and `just engine-drain` fails on a file the list does not name and on a listed file that is gone. `just engine-drain-prune` brings the list current by removing gone files; it never adds one.

## Where code leaving the engine goes

Each piece goes to the lowest crate that can hold it:

- **er-core:** pure types and rules. No file, process or thread (ADR 0084).
- **er-store:** disk. A read or write moves behind er-store's API, not into a crate of its own.
- **er-agent:** an agent's argv and the staging a run reads and writes.
- **er-git and er-github:** git and `gh` calls, behind their ports (ADR 0054, ADR 0026).
- **er-service:** only code that needs the Workspace actor, `WorkspaceDeps` or a port. A change that moves code into er-service says in its description why the code cannot live lower. Every front end reaches er-service, so it is the easiest place to put anything, and that is how the engine filled up.

OS hand-offs (clipboard, editor, file manager, `tar`) keep ADR 0021's shape: one `os_launch.rs` per crate, so a hand-off moves into the `os_launch.rs` of the crate that calls it.

## Order

Leaf first. A module moves when the crate it goes to can hold what it depends on; moving a module that still calls far into the engine only turns engine references into er-service references to the engine. `ai`, `storage` and `store_registry` go last, each after a design of its own: the registry names every artifact kind and storage lays out the stored paths, so moving them touches the stored format and is more than a file move.

## Choices that would surprise a reader

- **A moved item keeps an engine re-export.** Engine callers do not change in the step that moves the code; the re-export goes when its last caller has moved.
- **A move drops its comments (ADR 0076).** The moved file arrives without them and its `comment-budget.json` entry is pruned; the total may not rise. Schema and `--help` docs become explicit attributes, and a decision a comment held is in an ADR or a named test before the comment goes. The code is otherwise unchanged, so a reviewer can read it as a move.
- **The file list counts files; a second budget counts er-service's dependence.** A rename or a split inside the engine reads as a new file and fails. Code that grows inside a file already on the list is not caught by the list. `er-service-engine-imports.json` records, per er-service production file, how many `er_engine::` references it holds (tests uncounted, since their dev-dependency on the engine stays until the end). A count may not rise, a new file may not appear, and a fall fails until `just engine-drain-prune` shrinks the budget, so a lift that adds more references than it removes shows up as a failed check. Counts are text matches, so a glob import hides references the gate cannot see.
- **There is no accept mode.** Adding a line to the list is a hand edit that a reviewer sees.
- **The list is one path per line, in byte order.** Steps that delete different engine files edit different lines. A merge conflict in the list is settled by running the prune, not by picking a side.
- **This narrows ADR 0067 on er-agent.** That ADR says er-agent owns nothing about what to run, and that provider resolution, prompts and artifact output stay in the engine. An agent's argv and its run staging now belong to er-agent. What a run is for, its prompt and how its output becomes artifacts still do not; they leave the engine by the rule above, like everything else.

## Outcome

The engine drained and `er-engine` was deleted in #1019. `er-engine-files.txt`, `er-service-engine-imports.json` and the `just engine-drain` and `just engine-drain-prune` recipes went with it, so the gate this ADR set up is retired: there is no file left to add. The where-it-goes rules above still govern new code.

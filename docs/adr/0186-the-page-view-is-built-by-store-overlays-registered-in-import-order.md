# The page view is built by store overlays registered in import order

_Area: desktop-protocol._

## Context

The desktop page reads one view of the active tab, but no resource holds that view (ADR 0072). Each store lays its own fields over the tab strip's rows, and some stores read what an earlier one laid down. The pages and layouts that read the view (ADR 0161) do not know which store supplied which field.

## Decision

- **A store registers its overlay when its module loads, and the order of loading is the order of laying down.** The diff lays down the branch, the painted bucket and the file rows. The PR status and the review flow are read against what the diff laid, the reviewed marks go over the file rows, and the selection, whose jump to the next unreviewed file reads the marks, comes after them. Each store that depends on an earlier one imports it for its side effect alone. That import looks unused, and it is what holds the order.
- **The adapters the diff overlay reads never read the page view.** The page view runs the overlays to answer a read, so a read from inside one recurses until the stack overflows.
- **A reviewed write is refused until both `reviewed(tab)` and `diff(tab)` are held.** The two are fetched on their own, and until both arrive the rows the page draws can belong to the tab the registry left. A click would then send the new tab's key with the old tab's path, and `r` could read its direction from the old tab's mark.

## Consequences

- Removing a side-effect import, or letting a tool sort imports, can blank a field with no type error.
- A new store that reads another store's fields must import that store for its side effect, not only for its types.

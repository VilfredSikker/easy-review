# A desktop command names what the page painted

_Area: desktop-protocol._

The desktop page paints from resources it fetched, and the backend can move on before a click arrives: the active tab changes, the tab switches view bucket, the diff is filtered or re-parsed. A command therefore names the thing as the page saw it, in the backend's own terms, and the backend refuses or drops what no longer matches rather than applying it to whatever is current. ADR 0072 sets out the resources; ADR 0040 applies the same rule to PR card actions and the merge's head pin.

## Choices that would surprise a reader

- **A write painted from a resource sends back the view it read.** `annotations(tab)` and `reviewed(tab)` carry a `PaintedView`; a command that paints from them returns it, and the backend refuses the write once the tab shows another view, so a write painted against one view bucket cannot land in another after the tab switched under it.
- **Thread-adding commands target the painted tab, not the active one.** `AddQuestion` and its kin name the tab the page painted, whichever tab is active, and carry the painted row's `client_id`; the `Ack`'s `created` is the row's id, which keeps the confirming row on the painted key.
- **Review-flow controls name the bucket the page painted, and acceptance alone crosses a switch.** Every control except acceptance is refused when the tab now shows another bucket; acceptance still runs and answers in `created` how many findings it took. The code records no reason for exempting acceptance.
- **A file row's index is its position in the whole diff.** File commands name `source_index`, not the row's place in the filtered list, which would address the wrong file once a filter is on.
- **A checklist item's index is its toggle address.** The checklist stays in file order because `ToggleChecklistItem` names items by index; reordering it breaks toggles.
- **A checklist toggle rebuilds from the stored file.** `checklist_store::set_checked` and `toggle_checked` read the checklist under the scope lock, change the one item and write the result, so a rewrite an agent made after the page painted is kept rather than replaced by the page's copy. An item the stored file no longer holds is refused with `ChecklistItemMissing`.
- **A PR open carries what the sidebar row knew at hover time.** The open cache keeps a prefetched diff only while those facts still match, so a click never opens a prefetched diff of a PR that moved since.
- **A blame reply carries the `cache_key` it was computed for**, so a reply that arrives after the page moved to other hunks is dropped instead of painting wrong attributions.
- **Export options are all optional, and exclusion is by name.** An omitted category toggle is on, except `include_checklist` and `only_unresolved`, which are off; these defaults are part of the wire contract. `include_*_ids` keeps only the items named and `exclude_*_ids` drops them, so the page can leave an item out without listing items it never sees.

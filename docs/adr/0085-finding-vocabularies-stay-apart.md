# Producer, lens, category and risk names stay separate vocabularies

_Area: findings._

A finding is labelled from several overlapping word lists: the task kind that produced it, its lens (CONTEXT.md), its category, and a risk level. They share words (`professor`, `general`, `high`), which invites unifying them. They are kept apart because each is read by something that depends on its exact spelling or meaning.

## Choices that would surprise a reader

- **Producer ids map onto lenses; they are not lenses.** Producer ids are task kinds (`general`, `professor`, `expert:<id>`, `triage`). Anything that is not a named reviewer, including an unset kind and `triage`, which routes rather than producing findings, attributes to the general lens.
- **A finding row's `producers · category` tag leaves out the `general` raiser and collapses a category equal to the lens to one value, without touching the stored category.** Naming the fallback producer on every general row is noise. Sidecars written before the two fields were separated stored the producer in `category` (`professor · professor`); such a value cannot be told apart from a real category, and dropping a real defect kind costs more than showing it twice.
- **`RiskLevel::as_str` uses serde's lowercase names (`medium`), and the desktop's file-risk dot keeps its own shorter vocabulary (`med`).** The two are deliberately not interchangeable; unifying them would break one consumer. No further reason is recorded for the dot's shorter spelling.

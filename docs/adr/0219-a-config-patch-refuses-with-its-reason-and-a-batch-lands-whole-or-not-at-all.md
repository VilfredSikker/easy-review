# A config patch refuses with its reason, and a batch lands whole or not at all

_Area: desktop-protocol._

_Amends ADR 0185._

## Context

ADR 0185 had the risk rules page read the rule table back after each write,
because the settings actor dropped a risk rule edit it could not use without
saying so. The page could tell that a rule had not landed, but not why, so it
guessed at the reason ("not a pattern er can match") whatever the cause was.

The same ADR had the Inbox page's All and None buttons send one patch per
switch, in order, because there was no way to send several. A group of eight
switches meant eight writes, eight saves and eight pushes of the settings
resource, and a refusal partway through left the group half switched.

## Decision

- **A risk rule edit that the engine cannot use is refused with the reason.**
  `apply_config_patch` returns the reason the edit does not read or the rule
  is not usable, and the actor answers the command with that refusal before it
  changes or saves anything. The page shows the reason and no longer reads the
  table back to find out. The other keys keep their behaviour: a value of the
  wrong type is still ignored, since the hub only offers values the setter
  accepts.
- **`apply_config_patches` carries a list of patches and applies them as one
  edit.** The actor applies every patch to one copy of the config and keeps it
  only if none is refused, so the batch is one revision, one save and one push,
  or nothing. The Inbox page's All and None send one batch.
- **The wire stays additive.** The batch is a new command next to
  `apply_config_patch`, which keeps its shape. Nothing stored changes.

## Consequences

- A refusal that happens later, when the save itself fails, still rolls back
  after the reply (ADR 0069). The reason only covers what the engine can judge
  before saving.
- A front end that wants several settings to change together should send them
  as one batch rather than in sequence.

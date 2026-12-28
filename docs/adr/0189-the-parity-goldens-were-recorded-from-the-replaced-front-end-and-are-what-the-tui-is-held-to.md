# The parity goldens were recorded from the replaced front end and are what the TUI is held to

_Area: tooling._

The TUI was moved onto the service (ADR 0073) one behaviour at a time. Each behaviour was pinned first by recording the frames and the state that the front end the service replaced drew for it, so the move could be checked against what a person had been seeing. Those recordings are the parity goldens, and that front end no longer exists to record them again.

## Decision

- **A frozen test's result must equal its golden.** A test in a frozen module holds a guard, and each frame or state it checks must match the golden's check of the same order and step. Re-recording a golden, with `ER_UPDATE_GOLDENS`, changes what the TUI is held to, so it is reviewed as a behaviour change. The switch is refused under CI, so goldens are recorded locally.
- **A golden reads the same on every machine and in every year.** Text that belongs to the run is masked at its own width: temp directory names, run ids, clock times and elapsed times. A relative age grows with time and changes width as it does, so it becomes one fixed token and the rest of its row closes up.
- **The temp root is rewritten in the text a test feeds in, before a frame is drawn.** A longer root moves borders and truncation, and no mask applied to the drawn frame can undo that.
- **A test that stops short fails.** A test that stops running its last steps would still pass on the steps it ran, so when the guard drops it fails the test if the golden holds a check the test never reached.

## Consequences

- Where the TUI now differs on purpose from the recorded front end, the test drives the TUI to the recorded state, or removes the new row before it compares, rather than re-recording the golden.
- A golden directory must name a frozen module, and each golden file a test in it, so a renamed test cannot leave its golden behind unchecked.

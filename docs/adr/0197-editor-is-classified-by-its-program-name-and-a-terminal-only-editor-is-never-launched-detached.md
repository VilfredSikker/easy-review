# $EDITOR is classified by its program name, and a terminal-only editor is never launched detached

_Area: front-ends._

## Context

Both front ends open a file at a line in the person's editor. The TUI can lend its terminal to an editor that needs one (ADR 0073); the desktop has no terminal to lend and launches the editor detached. Nothing in `$EDITOR` says which kind of editor it is, and the arguments for "open this file at this line" differ between editors.

## Decision

`EditorCommand` in `crates/er-service/src/os_launch.rs` decides from the stem of the program name, lowercased.

- **A stem containing `code` or `cursor` is VS Code or a fork of it.** It gets the repository root and `-g <file>:<line>`, so the file opens in its repository's window.
- **A stem containing `zed` is Zed,** and gets the repository root and `<file>:<line>`.
- **Anything else gets `+<line> <file>`,** the form vi, Emacs, nano, Helix and most other editors read.
- **An unset `$EDITOR` means `code`.**
- **A program path that exists on disk is one word,** so a path with a space needs no quoting. Otherwise `$EDITOR` is split the way a shell would split it, and an unbalanced quote leaves it whole.
- **The TUI lends its terminal to any editor not known to open its own window.** A short list of windowed editors (`WINDOWED_EDITORS`) is the exception.
- **The desktop refuses only an editor that cannot open a window.** A detached launch runs with no stdin or stdout, which a terminal editor reads as end of input: it exits at once while the desktop reports the file opened. So the launch answers an error naming the editor when its stem is on the terminal-only list (`TERMINAL_ONLY_EDITORS`), or when it is `emacs` or `emacsclient` with a terminal flag. Every other editor is launched, because plain Emacs, `emacsclient -c` and editors nobody listed open a window of their own on a desktop with a display.
- **The desktop offers VS Code for an editor it refuses.** The open answers that the editor runs in a terminal, naming it, rather than failing, and the page shows that with a button that opens the same file and line in VS Code. VS Code is the offer because it is the editor an unset `$EDITOR` already means, and the desktop already has its own command for it.

## Consequences

- The two lists err in opposite directions on purpose. An unlisted windowed editor gets the TUI's screen, which costs a redraw when it returns. An unlisted terminal editor is launched detached by the desktop and exits unseen, the failure the refusal exists for, but only for editors rare enough to be missing from the terminal-only list. Adding an editor means adding its stem to the list it belongs on.
- The same `$EDITOR` can behave differently in the two front ends: plain `emacs` runs in the TUI's terminal and opens a frame from the desktop.
- The match is a substring test, so a program whose stem contains `code` (`vscode-wrapper`, `mycode`) is treated as VS Code.

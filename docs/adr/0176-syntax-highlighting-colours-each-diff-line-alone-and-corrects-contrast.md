# Syntax highlighting colours each diff line alone and corrects contrast on the diff's backgrounds

_Area: front-ends._

The desktop colours code with Shiki in a worker (ADR 0014). What it colours is stitched diff hunks, not a source file: a hunk can start inside a string or a comment whose opener lies outside the diff, such as the closing `"""` of a docstring shown as context. And the colours Shiki returns are calibrated for its own editor background, while the diff draws them over the theme's tinted add and delete backgrounds, and over a stronger tint for changed words, where muted and saturated tokens fall below a readable contrast. A faint comment over a green changed-word box measured about 1.4:1 on a light theme.

## Decision

- **Every line is tokenized alone, with fresh grammar state,** as the TUI does with syntect. A construct that opens outside the diff cannot flip the lexer into string or comment mode and colour every later line wrong. A multi-line construct inside the diff loses its colour past its first line; that is the cost.
- **Token colours on add and delete lines are nudged toward black or white, hue kept, only as far as needed to reach WCAG AA** against the background they actually land on, the changed-word tint included. Context lines keep the native palette, and a colour that already passes is left alone. A static per-theme table could not cover every pairing of theme and background, since the backgrounds are composited from the theme's tokens (ADR 0030).
- **The line and changed-word tints are named constants,** and the CSS variables and the derived backgrounds the corrector checks against are built from the same ones, so the corrector checks against the background that is drawn.
- **A line too long to draw (ADR 0029) is sent to the worker blank,** for every caller, the PR description's code fences included. The worker runs requests one at a time, so one huge line would otherwise hold every diff's colour behind it.

## Consequences

- A diff never shows a block comment or template string coloured across its lines.
- A new background the diff draws code on has to be given to the contrast corrector, or its tokens go unchecked.

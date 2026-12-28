# Themes are semantic tokens shared by both front ends

_Area: front-ends._

One token set per theme drives the TUI and the desktop app: `crates/er-tui/src/ui/themes.rs` defines the palettes and `desktop-ui/src/lib/themes.ts` mirrors them, each front end resolving the same names — through `crates/er-tui/src/ui/styles.rs` in Rust, through CSS custom properties on the document root in the webview. A theme supplies only anchors (canvas, surface, panel, border, text ladder, accents); borders, diff backgrounds, and interactive states are alpha-composited over the canvas. So a new theme is a data edit that touches no rendering code, and the two front ends cannot drift into looking like different products.

## Consequences

- Retired names (`ocean-depth`, `moonlight`, `daybreak`, `tokyo-night*`) still resolve, aliased to their nearest current theme, so a `display.theme` saved in config never breaks a launch. New aliases go in both files.
- Nothing compares the Rust and TypeScript palettes. A theme added to one side alone renders as the fallback (graphite) on the other, silently.
- The derived diff backgrounds reach past looks: the desktop's contrast pass (`desktop-ui/src/lib/diffContrast.ts`) corrects Shiki token colors against them to clear WCAG AA on every theme. Too little separation between a token and a composited add/delete background surfaces as the correction shifting that color, not as a failing check.

## Choices that would surprise a reader

- Arena reviewer colours come from theme tokens, not the hex the engine stamps on each reviewer, so they follow light and dark themes. A lens keeps the colour of what it watches for; plain models take the categorical commit series by position, which keeps neighbours distinct (`desktop-ui/src/lib/arena/arenaView.ts`).
- **Identity colours come from the categorical series, never from status tokens.** Some colours name a thing rather than a state: a commit, across the commits list, the Mark lines bars and the file chip, and a project's sidebar tile. Next to them sit CI dots, severity and diff colours, which carry meaning. So an identity colour comes from the categorical `--color-commit-N` series, which reuses each theme's accent colours (no new hex) in an order that keeps neighbours far apart in hue, and never from a status, risk or diff token, so a commit or a project never reads as "warning", "passing" or a severity by accident. A commit keeps its colour by its order in the list. A project keeps its colour by a hash of its name rather than a list index, so reordering or filtering the sidebar never recolours it. The series is six long, so two projects can share a colour. A new identity mark takes its colour from this series too. The Activity timeline's avatars do not follow this yet: they hash a person's name over a list that includes status tokens such as `--color-success` and `--color-info`.

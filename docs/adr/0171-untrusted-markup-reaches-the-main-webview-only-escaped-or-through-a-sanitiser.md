# Untrusted markup reaches the main webview only escaped or through a sanitiser

_Area: front-ends._

The main webview holds every app command, the terminal's spawn and write among them (ADR 0170). Several things a stranger or a model authors are drawn inside it as markup: a PR description and its conversation comments (GitHub-flavoured markdown with raw HTML), a markdown document in the diff, an image file that may be an SVG, a mermaid diagram from an agent or from a fence the PR author wrote, and the Tour's AI-written narratives. Each reaches the page through `{@html}` or an element that can run code. GitHub shows PR bodies and documents with their HTML, and a reviewer who sees less than GitHub shows misreads the PR, so refusing raw HTML outright was not an option. The reasons sat only in comments beside the `{@html}` sites.

## Decision

One rule for every surface: text that is not er's own is either escaped before any markup is added, or passed through a sanitiser with a fixed allowlist. Nothing a stranger wrote reaches `{@html}` any other way.

- **PR bodies and repo documents go through DOMPurify with a formatting allowlist.** Tags and attributes outside the allowlist are removed, data attributes are off, and in a PR body class names are kept only when they match er's own pattern. Widening an allowlist is a change to this record.
- **Every link is checked again after sanitising.** Only `http:` and `https:` links survive; an anchor with any other scheme becomes plain text, and `<picture>` sources are removed so the browser cannot pick an unchecked URL. Images are checked at the same point (ADR 0170).
- **An issue or PR reference that opens an app tab carries no `href`.** The app's external-link guard sends every `a[href]` to the system browser, so such a reference keeps its target in `data-er-*` attributes. They are set after sanitising, from values the renderer parsed itself, so a body cannot plant them, and the component routes a click, middle-click included, to the tab.
- **A private image is never requested by the webview.** An attachment's `<img>` starts without a source and is filled as it nears the viewport, through the backend's authenticated fetch (ADR 0026). The token never reaches the page, and a long body does not fetch every screenshot on open.
- **An SVG from the diff is shown only as an `<img>`.** Drawn as an image, an SVG cannot run its scripts or reach the page's DOM; inline `<svg>`, `<object>` and `<embed>` would let it. The preview takes no other route, whatever the file claims to be.
- **Highlighted output escapes its source first.** The export preview and fenced code add spans to text already escaped, so highlighting never feeds markup back into `{@html}` raw.
- **Mermaid draws in strict mode with no HTML labels.** `securityLevel: "strict"` and `flowchart.htmlLabels: false` leave a diagram with no click handlers, no links and no raw HTML; relaxing either opens a script path into the webview. Mermaid's own error graphic is off, so a parse failure rejects and the component draws its own error state.
- **Mermaid renders one diagram at a time, each right after its own `initialize`.** Its configuration is global and `initialize` is not queued with `render`, so a theme switch during a render drew it in the new theme and cached it under the old one. Renders therefore run on one chain, each setting the theme it was asked for. The library is loaded on first use, since it is large and most sessions draw no diagram, and a rendered SVG is cached by theme and source.
- **A Tour narrative is escaped first, then linked only to files in the diff.** Every text run and code block is escaped, and linking then adds anchors with escaped attributes only. A file reference, as a markdown link target or a code span, becomes a link only when it resolves to a file in this diff: the full path, with an optional `./` or `/` prefix and `:line` or `#L` suffix, or a path suffix such as a basename that exactly one drawn file ends with. Anything else stays text, so a narrative cannot send the reviewer to a file or URL it chose. Links and code spans are matched in one pass, so a code span inside a link label is never wrapped in a second anchor.

## Consequences

- A PR body renders close to GitHub's own view, but anything outside the allowlist (inline styles, an embedded video) is dropped rather than shown.
- Diagram nodes are never clickable and their labels are plain text. A page with many diagrams renders them one after another.
- A narrative reference to a file outside the diff, or an ambiguous basename, shows as text. Richer narrative markup would have to be sanitised, not trusted.
- A new `{@html}` site needs the same treatment and its own `eslint-disable-next-line svelte/no-at-html-tags` with the reason; the lint rule is what makes a reviewer look.

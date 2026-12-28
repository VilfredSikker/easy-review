# The main webview loads only the app, and remote images only from GitHub's own hosts

_Area: front-ends._

_Amended by ADR 0207: `connect-src` allows no remote host and `frame-src` is `'none'`._
_Amends ADR 0026._

The main webview holds every app command, the terminal's spawn and write among them, so what it may navigate to and what it may load decide what a page author, a PR author or a dev server can reach through it. Two pieces decide that: the Content Security Policy in the desktop's Tauri config and the navigation policy in `crates/er-desktop/src/main_webview_policy.rs`. Neither had a recorded reason, and the CSP allowed images from any `https:` host. A PR body, a comment or a markdown file in the diff with `![x](https://tracker.example/p.gif?pr=42)` was fetched as soon as it was drawn, which told the image's host the reviewer's IP address and when they looked. GitHub's own page sends such images through its camo proxy; `referrerpolicy="no-referrer"` hides only the page, not the visit.

## Decision

- **The main webview never loads remote content as a page.** It may navigate to `tauri:` and to http(s) on `localhost`, `127.0.0.1`, `[::1]` and `*.localhost`, where the bundled app and the dev server live. Any other http(s) navigation or new-window request opens in the system browser, and every other scheme is refused. A download is allowed only from a `blob:` URL the page made itself.
- **The review browser is not the main webview.** Previews run in their own child webviews with their own capability (ADRs 0136, 0148, 0149), so a remote site loaded there gains nothing the main webview holds.
- **Remote images come only from GitHub's own hosts.** The CSP's `img-src` allows `'self'`, `data:`, `blob:`, `https://github.com`, `https://*.githubusercontent.com` and the two local dev hosts, and no other https host. The CSP is the backstop, so a renderer that forgot the check below still cannot reach another host.
- **The renderers check every image after the sanitiser.** The PR description and Document Preview look at each `<img>` that survived DOMPurify, so raw HTML in the source is held to the same rule as markdown. An image on a GitHub host loads; one from any other host is replaced by "Image from <host> not loaded", a link that opens the image in the system browser. When the image already sits inside a link, as a badge usually does, the placeholder is plain text inside that link, so one anchor is never nested in another. An image that is not `https`, or whose URL carries credentials or a port, stays text.
- **A private attachment goes through the backend's authenticated fetch (ADR 0026).** In a PR description, an image that may sit behind the viewer's GitHub session is fetched by the backend with the `gh` token, refused over its size cap or when it is not an image, and handed to the page as a `data:` URL. That is now the only path by which a remote image reaches the page other than a direct load from GitHub. The front end's list of attachment routes is kept in step with `route` in `crates/er-desktop/src/github_image.rs`, and its host list with the CSP: a host added to one is added to the others, and the addition is a change to this record.

## Consequences

- Badges and screenshots hosted outside GitHub (shields, a CDN, a docs site) do not show until the reviewer clicks through. That is the trade: privacy over a complete render.
- `connect-src` and `frame-src` still allow any `https:` host. Narrowing them to the hosts the page needs is the open follow-up, and a change to either belongs in this record.

# easy-review (`er`)

A git diff review tool built for developers who use AI coding assistants. Ships as a terminal TUI (`er`) and a desktop app (Tauri + Svelte) — both share the same review engine and data.

AI writes code faster than you can review it. `er` makes review fast, navigable, and live-updating.

![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)
![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)

## Quick start

```bash
curl -fsSL https://raw.githubusercontent.com/VilfredSikker/easy-review/main/install.sh | bash
```

Installs a pre-built binary to `~/.local/bin/`. Then, from any git repository:

```bash
er
```

That's it — `er` diffs your current branch against an auto-detected base (main/master/develop) and opens the TUI. No config or setup required. Requires `git`; the optional `gh` CLI adds GitHub PR support.

### From source

```bash
git clone https://github.com/VilfredSikker/easy-review.git
cd easy-review
cargo install --path crates/er-tui
```

Requires Rust 1.88+.

## Desktop app

A graphical front end for the same review engine — split diffs, an embedded terminal and browser, a multi-model review arena, and point-and-click settings. It reads and writes the same review data as the terminal, so you can use both side by side.

Each release on the [Releases page](https://github.com/VilfredSikker/easy-review/releases) carries a signed and notarized `.dmg` for Apple Silicon. Download it, open it, and drag **Easy Review** into Applications.

Intel Macs, Linux, and Windows aren't packaged yet — build from source instead.

**Prerequisites:** [Rust 1.88+](https://rustup.rs), the Tauri CLI (`cargo install tauri-cli --locked`), and [bun](https://bun.sh) for the frontend. On Linux you'll also need the [WebKitGTK build dependencies](https://v2.tauri.app/start/prerequisites/#linux). The scripts below check for these and `bun install` the frontend on first run.

```bash
git clone https://github.com/VilfredSikker/easy-review.git
cd easy-review
./scripts/tauri-dev.sh           # dev shell with hot reload
./scripts/tauri-build.sh         # release bundle for your machine
```

See [Installation](https://vilfredsikker.github.io/easy-review/guide/installation.html#desktop-app) for install details.

## MCP server (`er-mcp`)

A stdio [MCP](https://modelcontextprotocol.io) server for PR triage from Cursor/Claude/Codex/OpenCode — top priority PRs,
low-hanging fruit, production-only diff line counts, and client-owned AI sidecar upload.

**Setup guide:** [MCP Server Setup](https://vilfredsikker.github.io/easy-review/guide/mcp.html)
(also in-repo: [`docs/guide/mcp.html`](docs/guide/mcp.html)) — `claude mcp add` / `codex mcp add`, Cursor `mcp.json`, and OpenCode `opencode.json`.

```bash
# Agent skills — installs all ER skills globally
bunx @easy-review/skills
# or: npx @easy-review/skills -s er-review

# MCP via npm
npx -y easy-review-mcp

# Or build MCP from source
cargo install --path crates/er-mcp
```

Tool reference: [`crates/er-mcp/README.md`](crates/er-mcp/README.md).
Skills installer: [`npm/skills`](npm/skills/) (`bunx @easy-review/skills`).

## PR bot (GitHub Action)

Runs the AI review flow on every push to a pull request and posts its Important, Confirmed findings as line comments
and one summary, edited in place on the next push. The review job holds no GitHub token; a separate post job, which
starts no agent, posts.

Guide: [PR bot](https://vilfredsikker.github.io/easy-review/guide/pr-bot.html) — in-repo: [`docs/guide/pr-bot.html`](docs/guide/pr-bot.html), example workflow: [`docs/examples/pr-bot.yml`](docs/examples/pr-bot.yml).

## Herdr plugin

[Herdr](https://herdr.dev) users can install the Easy Review plugin to open `er` in a workspace tab, auto-open review on new worktrees, and Ctrl-click GitHub PR links (`er --remote`). Listed on [herdr.dev/plugins](https://herdr.dev/plugins/).

```bash
herdr plugin install VilfredSikker/easy-review/tools/herdr-easy-review --yes
```

Guide: [Herdr integration](https://vilfredsikker.github.io/easy-review/guide/herdr.html) — in-repo: [`docs/guide/herdr.html`](docs/guide/herdr.html), sources: [`tools/herdr-easy-review`](tools/herdr-easy-review).

## Documentation

📚 The full guide is at **[vilfredsikker.github.io/easy-review/guide](https://vilfredsikker.github.io/easy-review/guide/)** — [installation](https://vilfredsikker.github.io/easy-review/guide/installation.html), [quick start](https://vilfredsikker.github.io/easy-review/guide/quick-start.html), core concepts, keybindings, the AI review workflow, configuration, storage, GitHub sync, and troubleshooting for both the terminal UI and the desktop app.

## License

MIT

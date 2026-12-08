#!/usr/bin/env bash

preflight_desktop() {
  local root="$1"

  if ! command -v cargo >/dev/null 2>&1; then
    cat >&2 <<'EOF'
error: cargo (Rust toolchain) is not installed (or not on PATH).

The desktop app is built with Rust. Install it once:

    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

open a new shell so cargo is on PATH, then re-run this script.
EOF
    return 1
  fi

  if ! cargo tauri --version >/dev/null 2>&1; then
    cat >&2 <<'EOF'
error: the Tauri CLI (cargo-tauri) is not installed.

The desktop app builds with Tauri, which provides the `cargo tauri` subcommand.
Install it once:

    cargo install tauri-cli --locked

then re-run this script.
EOF
    return 1
  fi

  if ! command -v bun >/dev/null 2>&1; then
    cat >&2 <<'EOF'
error: bun is not installed (or not on PATH).

The desktop frontend (desktop-ui) builds with bun. Install it once:

    curl -fsSL https://bun.sh/install | bash      # or: brew install oven-sh/bun/bun

open a new shell so bun is on PATH, then re-run this script.
EOF
    return 1
  fi

  local ui="$root/desktop-ui"
  local stamp="$ui/node_modules/.er-bun-install"
  local want
  want="$(cat "$ui/bun.lock" "$ui/package.json" | cksum)"
  if [[ ! -f "$stamp" || "$(cat "$stamp")" != "$want" ]]; then
    echo "preflight: installing desktop-ui dependencies (bun install)…" >&2
    (cd "$ui" && bun install --frozen-lockfile) || return 1
    printf '%s\n' "$want" > "$stamp"
  fi
}

#!/usr/bin/env bash
set -euo pipefail

REPO="VilfredSikker/easy-review"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
VERSION=""

usage() {
    echo "Install er (easy-review) — terminal git diff reviewer"
    echo ""
    echo "Usage: install.sh [OPTIONS]"
    echo ""
    echo "Options:"
    echo "  --version VERSION   Install a specific version (e.g., v0.1.0)"
    echo "  --dir DIR           Install directory (default: ~/.local/bin)"
    echo "  --uninstall         Remove er binary, config, and review data"
    echo "  --yes               Skip uninstall confirmation"
    echo "  --dry-run           List uninstall paths without deleting"
    echo "  --keep-data         Keep managed review storage"
    echo "  --keep-config       Keep config.toml and agents.toml, and ~/.config/er"
    echo "  --keep-apps         Keep the er binary and desktop app"
    echo "  --allow-unverified  Install a release that publishes no SHA256SUMS"
    echo "  --help              Show this help"
    echo ""
    echo "Examples:"
    echo "  curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | bash"
    echo "  curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | bash -s -- --version v0.1.0"
    echo "  curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | bash -s -- --uninstall"
}

UNINSTALL=0
YES=0
DRY_RUN=0
KEEP_DATA=0
KEEP_CONFIG=0
KEEP_APPS=0
ALLOW_UNVERIFIED=0

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

PIPED=0
if [[ -z "${BASH_SOURCE[0]:-}" && ! -t 0 ]]; then
    PIPED=1
fi

require_terminal() {
    if ! (: </dev/tty) 2>/dev/null; then
        echo "No terminal to confirm on. Pass --yes to uninstall without a prompt." >&2
        exit 1
    fi
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --version) VERSION="$2"; shift 2 ;;
        --dir) INSTALL_DIR="$2"; shift 2 ;;
        --uninstall) UNINSTALL=1; shift ;;
        --yes|-y) YES=1; shift ;;
        --dry-run) DRY_RUN=1; shift ;;
        --keep-data) KEEP_DATA=1; shift ;;
        --keep-config) KEEP_CONFIG=1; shift ;;
        --keep-apps) KEEP_APPS=1; shift ;;
        --allow-unverified) ALLOW_UNVERIFIED=1; shift ;;
        --help) usage; exit 0 ;;
        *) echo "Unknown option: $1"; usage; exit 1 ;;
    esac
done

if [[ "$UNINSTALL" -eq 1 ]]; then
    ASK_TERMINAL=0
    if [[ "$YES" -eq 0 && "$DRY_RUN" -eq 0 && "$PIPED" -eq 1 ]]; then
        require_terminal
        ASK_TERMINAL=1
    fi
    if command -v er >/dev/null 2>&1; then
        args=(uninstall)
        [[ "$YES" -eq 1 ]] && args+=(--yes)
        [[ "$DRY_RUN" -eq 1 ]] && args+=(--dry-run)
        [[ "$KEEP_DATA" -eq 1 ]] && args+=(--keep-data)
        [[ "$KEEP_CONFIG" -eq 1 ]] && args+=(--keep-config)
        [[ "$KEEP_APPS" -eq 1 ]] && args+=(--keep-apps)
        if [[ "$ASK_TERMINAL" -eq 1 ]]; then
            exec er "${args[@]}" </dev/tty
        fi
        exec er "${args[@]}"
    fi

    echo "er is not on PATH — removing common locations manually…"
    echo "(best-effort path list aligned with er-service's uninstall categories; prefer re-running with er on PATH)"

    xdg_or() { case "$1" in /*) printf '%s' "$1" ;; *) printf '%s' "$2" ;; esac; }
    config_home="$(xdg_or "${XDG_CONFIG_HOME:-}" "$HOME/.config")"
    data_home="$(xdg_or "${XDG_DATA_HOME:-}" "$HOME/.local/share")"
    cache_home="$(xdg_or "${XDG_CACHE_HOME:-}" "$HOME/.cache")"
    os="$(uname -s)"

    paths=()

    add_storage() {
        local base="$1" dir entry kept=()
        if [[ "$KEEP_CONFIG" -eq 1 ]]; then
            for entry in "$base"/{,v1/}{config,agents}.toml{,.*}; do
                [[ -e "$entry" || -L "$entry" ]] && kept+=("$entry")
            done
        fi
        if [[ "${#kept[@]}" -eq 0 ]]; then
            paths+=("$base")
            return 0
        fi
        for dir in "$base" "$base/v1"; do
            for entry in "$dir"/* "$dir"/.[!.]* "$dir"/..?*; do
                [[ -e "$entry" || -L "$entry" ]] || continue
                case "$entry" in
                    "$base/v1") ;;
                    "$dir"/config.toml | "$dir"/config.toml.* | "$dir"/agents.toml | "$dir"/agents.toml.*) ;;
                    *) paths+=("$entry") ;;
                esac
            done
        done
    }

    if [[ "$KEEP_CONFIG" -eq 0 ]]; then
        paths+=("$config_home/er")
        if [[ "$os" == "Darwin" ]]; then
            paths+=("$HOME/Library/Application Support/er")
        fi
    fi
    if [[ "$KEEP_DATA" -eq 0 ]]; then
        add_storage "$data_home/easy-review"
        paths+=("$data_home/com.reshape.easy-review")
        paths+=("$data_home/Easy Review")
        paths+=("$cache_home/com.reshape.easy-review")
        paths+=("$cache_home/Easy Review")
        paths+=("$cache_home/er")
        if [[ "$os" == "Darwin" ]]; then
            add_storage "$HOME/Library/Application Support/easy-review"
            paths+=("$HOME/Library/Application Support/com.reshape.easy-review")
            paths+=("$HOME/Library/Application Support/Easy Review")
            paths+=("$HOME/Library/Caches/com.reshape.easy-review")
            paths+=("$HOME/Library/Caches/Easy Review")
            paths+=("$HOME/Library/Caches/er")
        fi
    fi
    paths+=("$HOME/.cache/er")
    paths+=("$cache_home/er")
    paths+=("$cache_home/easy-review")
    if [[ "$os" == "Darwin" ]]; then
        paths+=("$HOME/Library/Caches/easy-review")
    fi
    if [[ "$KEEP_APPS" -eq 0 ]]; then
        paths+=("${INSTALL_DIR}/er" "$HOME/.local/bin/er" "$HOME/.cargo/bin/er")
        paths+=("/usr/local/bin/er" "/opt/homebrew/bin/er")
        if [[ "$os" == "Darwin" ]]; then
            paths+=("/Applications/Easy Review.app" "$HOME/Applications/Easy Review.app")
        elif [[ "$os" == "Linux" ]]; then
            paths+=("$HOME/.local/share/applications/easy-review.desktop")
            paths+=("$HOME/.local/bin/easy-review" "/usr/local/bin/easy-review")
        fi
    fi

    deduped=()
    for p in "${paths[@]}"; do
        skip=0
        for d in "${deduped[@]+"${deduped[@]}"}"; do
            [[ "$d" == "$p" ]] && skip=1 && break
        done
        [[ "$skip" -eq 0 ]] && deduped+=("$p")
    done
    paths=("${deduped[@]}")

    if [[ "$DRY_RUN" -eq 1 ]]; then
        echo "(dry-run) would remove:"
        for p in "${paths[@]}"; do
            echo "  $p"
        done
        exit 0
    fi

    if [[ "$YES" -ne 1 ]]; then
        printf "Type uninstall to confirm: "
        if [[ "$ASK_TERMINAL" -eq 1 ]]; then
            read -r confirm </dev/tty
        else
            read -r confirm
        fi
        if [[ "$confirm" != "uninstall" ]]; then
            echo "Cancelled."
            exit 0
        fi
    fi

    for p in "${paths[@]}"; do
        if [[ -e "$p" || -L "$p" ]]; then
            rm -rf "$p" 2>/dev/null || true
        fi
    done
    echo "Done."
    exit 0
fi

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
    Darwin) OS_TARGET="apple-darwin" ;;
    Linux)  OS_TARGET="unknown-linux-gnu" ;;
    *)      echo "Unsupported OS: $OS"; exit 1 ;;
esac

case "$ARCH" in
    x86_64|amd64)   ARCH_TARGET="x86_64" ;;
    arm64|aarch64)  ARCH_TARGET="aarch64" ;;
    *)              echo "Unsupported architecture: $ARCH"; exit 1 ;;
esac

TARGET="${ARCH_TARGET}-${OS_TARGET}"

if [[ -z "$VERSION" ]]; then
    VERSION=$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" | grep '"tag_name"' | sed -E 's/.*"tag_name": *"([^"]+)".*/\1/')
    if [[ -z "$VERSION" ]]; then
        echo "Failed to fetch latest version. Try: install.sh --version v0.1.0"
        exit 1
    fi
fi

TARBALL="er-${TARGET}.tar.gz"
URL="https://github.com/$REPO/releases/download/$VERSION/$TARBALL"

echo "Installing er $VERSION ($TARGET)..."

mkdir -p "$INSTALL_DIR"

TMPDIR="$(mktemp -d "${TMPDIR:-/tmp}/er-install.XXXXXX")"
STAGED="$INSTALL_DIR/.er-install.$$"
trap 'rm -rf "$TMPDIR" "$STAGED"' EXIT

if ! curl -fsSL "$URL" -o "$TMPDIR/$TARBALL"; then
    echo "Download failed. Check that $VERSION exists for $TARGET."
    echo "Available releases: https://github.com/$REPO/releases"
    exit 1
fi

if curl -fsSL "https://github.com/$REPO/releases/download/$VERSION/SHA256SUMS" -o "$TMPDIR/SHA256SUMS"; then
    EXPECTED="$(awk -v name="$TARBALL" '$2 == name || $2 == "*" name { print $1; exit }' "$TMPDIR/SHA256SUMS")"
    if [[ -z "$EXPECTED" ]]; then
        echo "SHA256SUMS of $VERSION does not list $TARBALL. Nothing was installed." >&2
        exit 1
    fi
    ACTUAL="$(sha256_of "$TMPDIR/$TARBALL")"
    if [[ "$EXPECTED" != "$ACTUAL" ]]; then
        echo "Checksum mismatch: $TARBALL has $ACTUAL, SHA256SUMS says $EXPECTED. Nothing was installed." >&2
        exit 1
    fi
elif [[ "$ALLOW_UNVERIFIED" -eq 1 ]]; then
    echo "Warning: no SHA256SUMS for $VERSION; installing $TARBALL unverified." >&2
else
    echo "Could not fetch SHA256SUMS for $VERSION, so $TARBALL cannot be verified." >&2
    echo "Releases before v0.5.9 publish none; pass --allow-unverified to install one." >&2
    exit 1
fi

tar -xzf "$TMPDIR/$TARBALL" -C "$TMPDIR" er
cp "$TMPDIR/er" "$STAGED"
chmod 755 "$STAGED"
if ! TRIAL="$("$STAGED" --version 2>&1)"; then
    echo "er $VERSION does not run on this machine, so nothing was replaced:" >&2
    echo "  $TRIAL" >&2
    exit 1
fi
mv -f "$STAGED" "$INSTALL_DIR/er"
echo "Installed er $VERSION to $INSTALL_DIR/er"

case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        echo ""
        echo "Add to your PATH if not already there:"
        echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
        ;;
esac

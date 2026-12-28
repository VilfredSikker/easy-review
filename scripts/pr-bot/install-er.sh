#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "usage: install-er.sh <version> <dest-dir>" >&2
  echo "  version: '' (this checkout's Cargo.toml version), 'latest', 'vX.Y.Z' or 'source'" >&2
  exit 2
}

[ "$#" -eq 2 ] || usage
version="$1"
dest="$2"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
releases="${ER_RELEASES_URL:-https://github.com/VilfredSikker/easy-review/releases}"

fail() {
  echo "::error::$*" >&2
  exit 1
}

target_triple() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os/$arch" in
    Linux/x86_64) echo x86_64-unknown-linux-gnu ;;
    Darwin/arm64 | Darwin/aarch64) echo aarch64-apple-darwin ;;
    Darwin/x86_64) echo x86_64-apple-darwin ;;
    *) fail "er publishes no release binary for $os/$arch; use version: source" ;;
  esac
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

cargo_version() {
  local found
  found="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)"
  [ -n "$found" ] || fail "cannot read the version from $root/Cargo.toml"
  echo "v$found"
}

latest_tag() {
  local effective
  effective="$(curl -fsSL --retry 3 -o /dev/null -w '%{url_effective}' "$releases/latest")" \
    || fail "cannot resolve the latest release at $releases/latest"
  case "$effective" in
    */tag/v*) echo "${effective##*/tag/}" ;;
    *) fail "the latest release resolved to $effective, which names no tag" ;;
  esac
}

install_release() {
  local tag="$1" triple asset expected actual
  triple="$(target_triple)"
  asset="er-$triple.tar.gz"
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  curl -fsSL --retry 3 -o "$work/$asset" "$releases/download/$tag/$asset" \
    || fail "cannot download $asset from release $tag"
  curl -fsSL --retry 3 -o "$work/SHA256SUMS" "$releases/download/$tag/SHA256SUMS" \
    || fail "release $tag has no SHA256SUMS, so $asset cannot be verified"
  expected="$(awk -v name="$asset" '$2 == name || $2 == "*" name { print $1 }' "$work/SHA256SUMS" | head -1)"
  [ -n "$expected" ] || fail "SHA256SUMS of release $tag does not list $asset"
  actual="$(sha256_of "$work/$asset")"
  [ "$expected" = "$actual" ] || fail "$asset of release $tag has sha256 $actual, but SHA256SUMS says $expected"
  tar -xzf "$work/$asset" -C "$work" er
  mkdir -p "$dest"
  install -m 0755 "$work/er" "$dest/er"
  echo "installed er $tag ($triple), sha256 $actual"
}

install_source() {
  local channel target_dir
  command -v cargo >/dev/null 2>&1 || fail "version: source needs cargo on PATH"
  channel="$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$root/rust-toolchain.toml" | head -1)"
  if [ -n "$channel" ] && command -v rustup >/dev/null 2>&1; then
    rustup toolchain install "$channel" --profile minimal
  fi
  target_dir="${CARGO_TARGET_DIR:-${RUNNER_TEMP:-$root}/er-source-target}"
  (cd "$root" && CARGO_TARGET_DIR="$target_dir" cargo build --release --locked -p er-tui)
  mkdir -p "$dest"
  install -m 0755 "$target_dir/release/er" "$dest/er"
  echo "installed er from source at $root"
}

case "$version" in
  source) install_source ;;
  latest) install_release "$(latest_tag)" ;;
  "") install_release "$(cargo_version)" ;;
  v*) install_release "$version" ;;
  *) install_release "v$version" ;;
esac

review_help="$("$dest/er" review --help 2>&1 || true)"
if [[ "$review_help" != *--post* ]]; then
  fail "this er has no \`er review\` command; pick a release that has it, or use version: source"
fi

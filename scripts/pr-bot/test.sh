#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
work="$(mktemp -d)"
server_pid=""
cleanup() {
  if [ -n "$server_pid" ]; then
    kill "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

failures=0
pass() { echo "ok - $1"; }
flunk() {
  echo "not ok - $1"
  failures=$((failures + 1))
}

case "$(uname -s)/$(uname -m)" in
  Linux/x86_64) triple=x86_64-unknown-linux-gnu ;;
  Darwin/arm64 | Darwin/aarch64) triple=aarch64-apple-darwin ;;
  Darwin/x86_64) triple=x86_64-apple-darwin ;;
  *) echo "skip: no er release binary for this platform"; exit 0 ;;
esac
asset="er-$triple.tar.gz"
cargo_tag="v$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)"

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

make_release() {
  local kind="$2" dir="$work/site/download/$1" bin="$work/build-$1"
  mkdir -p "$dir" "$bin"
  if [ "$kind" = no-review ]; then
    cat >"$bin/er" <<'SH'
#!/bin/sh
echo "Usage: er [OPTIONS] [PATHS]... [COMMAND]"
echo "Commands: uninstall update"
exit 0
SH
  else
    cat >"$bin/er" <<'SH'
#!/bin/sh
if [ "$1 $2" = "review --help" ]; then
  echo "Usage: er review [OPTIONS] --pr <PR>"
  echo "      --post  Post the stored review to the pull request; starts no agent"
  exit 0
fi
exit 2
SH
  fi
  chmod +x "$bin/er"
  tar -czf "$dir/$asset" -C "$bin" er
  case "$kind" in
    no-sums) ;;
    unlisted) echo "0000  er-other.tar.gz" >"$dir/SHA256SUMS" ;;
    bad-sum) echo "$(printf '%064d' 0)  $asset" >"$dir/SHA256SUMS" ;;
    *) echo "$(sha256_of "$dir/$asset")  $asset" >"$dir/SHA256SUMS" ;;
  esac
}

make_release v9.9.9 good
make_release "$cargo_tag" good
make_release v1.1.1 no-sums
make_release v2.2.2 unlisted
make_release v3.3.3 bad-sum
make_release v4.4.4 no-review

cat >"$work/serve.py" <<'PY'
import http.server
import sys

class Handler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/latest":
            self.send_response(302)
            self.send_header("Location", "/tag/v9.9.9")
            self.end_headers()
            return
        if self.path.startswith("/tag/"):
            self.send_response(200)
            self.end_headers()
            return
        super().do_GET()

    def log_message(self, *args):
        pass

server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), lambda *a: Handler(*a, directory=sys.argv[1]))
print(server.server_address[1], flush=True)
server.serve_forever()
PY
python3 -I "$work/serve.py" "$work/site" >"$work/port" &
server_pid=$!
for _ in $(seq 50); do
  [ -s "$work/port" ] && break
  sleep 0.1
done
port="$(head -1 "$work/port")"
export ER_RELEASES_URL="http://127.0.0.1:$port"

install_case() {
  local name="$1" version="$2" expect="$3" pattern="$4" dest="$work/dest-$RANDOM" log="$work/log-$RANDOM" got=ok
  bash "$here/install-er.sh" "$version" "$dest" >"$log" 2>&1 || got=fail
  if [ "$got" = "$expect" ] && grep -q -- "$pattern" "$log" && { [ "$got" = fail ] || [ -x "$dest/er" ]; }; then
    pass "$name"
  else
    flunk "$name: got $got, want $expect matching '$pattern'"
    cat "$log"
  fi
}

install_case "a tag installs and verifies" v9.9.9 ok "installed er v9.9.9"
install_case "a bare version gets a v" 9.9.9 ok "installed er v9.9.9"
install_case "empty installs the checkout's Cargo.toml version" "" ok "installed er $cargo_tag"
install_case "latest follows the redirect to its tag" latest ok "installed er v9.9.9"
install_case "a release with no SHA256SUMS is refused" v1.1.1 fail "has no SHA256SUMS"
install_case "an asset SHA256SUMS does not list is refused" v2.2.2 fail "does not list $asset"
install_case "a checksum mismatch is refused" v3.3.3 fail "but SHA256SUMS says"
install_case "a missing release is refused" v0.0.1 fail "cannot download $asset"
install_case "a binary without er review is refused" v4.4.4 fail "no \`er review\`"

fake="$work/fake-er"
cat >"$fake" <<'SH'
#!/bin/sh
echo "args: $*"
exit "${FAKE_EXIT:-0}"
SH
chmod +x "$fake"

run_case() {
  local name="$1" mode="$2" fake_exit="$3" fail_on="$4" want="$5" want_args="$6" summary="$work/summary-$RANDOM" log="$work/log-$RANDOM" code=0
  ER="$fake" FAKE_EXIT="$fake_exit" ER_FAIL_ON_IMPORTANT="$fail_on" ER_BASE="${7:-}" GITHUB_STEP_SUMMARY="$summary" \
    bash "$here/run-er.sh" "$mode" 42 >"$log" 2>&1 || code=$?
  if [ "$code" = "$want" ] && grep -qx -- "args: $want_args" "$log" && grep -q "exit $fake_exit" "$summary"; then
    pass "$name"
  else
    flunk "$name: exit $code (want $want)"
    cat "$log"
  fi
}

run_case "review: clean passes" review 0 false 0 "review --pr 42"
run_case "review: Important findings pass, the post job decides" review 1 true 0 "review --pr 42"
run_case "review: an error fails" review 2 false 2 "review --pr 42"
run_case "review: a base is passed on" review 0 false 0 "review --pr 42 --base origin/main" origin/main
run_case "post: Important findings pass by default" post 1 false 0 "review --pr 42 --post"
run_case "post: Important findings fail when asked" post 1 true 1 "review --pr 42 --post"
run_case "post: an error fails" post 2 false 2 "review --pr 42 --post"

loud="$work/loud-er"
cat >"$loud" <<'SH'
#!/bin/sh
echo '::error::planted by a finding'
echo 'a title with ``` in it'
exit 0
SH
chmod +x "$loud"
ER="$loud" GITHUB_STEP_SUMMARY="$work/loud-summary" bash "$here/run-er.sh" review 42 >"$work/loud-log" 2>&1 || true
stop="$(sed -n 's/^::stop-commands::\(.*\)$/\1/p' "$work/loud-log")"
if [ -n "$stop" ] && [ "$(sed -n 1p "$work/loud-log")" = "::stop-commands::$stop" ] \
  && grep -qx "::$stop::" "$work/loud-log" \
  && [ "$(grep -n '^::error::planted' "$work/loud-log" | cut -d: -f1)" -lt "$(grep -nx "::$stop::" "$work/loud-log" | cut -d: -f1)" ]; then
  pass "er's output runs with workflow commands stopped"
else
  flunk "er's output runs with workflow commands stopped"
  cat "$work/loud-log"
fi
if [ "$(grep -c '^````$' "$work/loud-summary")" = 2 ]; then
  pass "a fence in er's output does not close the summary's fence"
else
  flunk "a fence in er's output does not close the summary's fence"
  cat "$work/loud-summary"
fi

if ER="$fake" bash "$here/run-er.sh" review "12; rm -rf /" >/dev/null 2>&1; then
  flunk "a pull request number that is not a number is refused"
else
  pass "a pull request number that is not a number is refused"
fi

if python3 -I - "$root/docs/guide/pr-bot.html" "$root/docs/examples/pr-bot.yml" <<'PY'
import html, re, sys
page = open(sys.argv[1]).read()
blocks = [html.unescape(b) for b in re.findall(r"<pre><code>(.*?)</code></pre>", page, re.S)]
example = open(sys.argv[2]).read()
sys.exit(0 if any(b.strip() == example.strip() for b in blocks) else 1)
PY
then
  pass "the guide shows the example workflow as it is"
else
  flunk "the guide's workflow differs from docs/examples/pr-bot.yml"
fi

if [ "$failures" -gt 0 ]; then
  echo "$failures failed"
  exit 1
fi
echo "all passed"

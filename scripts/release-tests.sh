#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/er-release-tests.XXXXXX")"
trap 'rm -rf "$work"' EXIT

shell="${ER_TEST_BASH:-/bin/bash}"
failures=0
pass() { echo "ok - $1"; }
flunk() {
  echo "not ok - $1"
  failures=$((failures + 1))
}
check() {
  local name="$1"
  shift
  if "$@"; then pass "$name"; else flunk "$name"; fi
}

case "$(uname -s)/$(uname -m)" in
  Linux/x86_64) triple=x86_64-unknown-linux-gnu ;;
  Darwin/arm64 | Darwin/aarch64) triple=aarch64-apple-darwin ;;
  Darwin/x86_64) triple=x86_64-apple-darwin ;;
  *) echo "skip: no er release binary for this platform"; exit 0 ;;
esac
asset="er-$triple.tar.gz"

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

mkdir -p "$work/bin" "$work/home" "$work/site"
cat >"$work/bin/curl" <<'SH'
#!/usr/bin/env bash
out="" url=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    -*) shift ;;
    *) url="$1"; shift ;;
  esac
done
from="$ER_TEST_SITE/${url##*/download/}"
[ -f "$from" ] || exit 22
cp "$from" "$out"
SH
chmod +x "$work/bin/curl"

make_release() {
  local tag="$1" code="$2" sums="$3" dir="$work/site/$1" build="$work/build-$1"
  mkdir -p "$dir" "$build"
  printf '#!/bin/sh\necho "er %s"\nexit %s\n' "$tag" "$code" >"$build/er"
  chmod +x "$build/er"
  tar -czf "$dir/$asset" -C "$build" er
  case "$sums" in
    none) ;;
    unlisted) echo "0000  er-other.tar.gz" >"$dir/SHA256SUMS" ;;
    wrong) echo "$(printf '%064d' 0)  $asset" >"$dir/SHA256SUMS" ;;
    *) echo "$(sha256_of "$dir/$asset")  $asset" >"$dir/SHA256SUMS" ;;
  esac
}

isolated() {
  env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME \
    HOME="$work/home" ER_TEST_SITE="$work/site" PATH="$work/bin:/usr/bin:/bin" "$@"
}

install_release() {
  local dir="$1"
  shift
  isolated "$shell" "$root/install.sh" --dir "$dir" "$@" >"$work/out" 2>&1
}

installed_says() { [ "$("$1/er" 2>/dev/null || true)" = "$2" ]; }
no_staged_file() { [ -z "$(find "$1" -name '.er-install.*')" ]; }

make_release v1.0.0 0 good
make_release v1.0.1 0 wrong
make_release v1.0.2 0 unlisted
make_release v1.0.3 0 none
make_release v1.0.4 1 good

dest="$work/dest"
check "a release that matches SHA256SUMS installs" install_release "$dest" --version v1.0.0
check "the installed er is that release" installed_says "$dest" "er v1.0.0"

for tag in v1.0.1 v1.0.2 v1.0.3; do
  if install_release "$dest" --version "$tag"; then
    flunk "$tag installed without a matching checksum"
  else
    pass "$tag is refused"
  fi
  check "$tag leaves the old er" installed_says "$dest" "er v1.0.0"
done
if install_release "$dest" --version v1.0.1 --allow-unverified; then
  flunk "--allow-unverified installed a mismatched archive"
else
  pass "--allow-unverified still refuses a mismatch"
fi
if install_release "$dest" --version v1.0.4; then
  flunk "an er that cannot run was installed"
else
  pass "an er that cannot run is refused"
fi
check "a refused er leaves the old one" installed_says "$dest" "er v1.0.0"
check "no staged file is left" no_staged_file "$dest"
check "--allow-unverified installs a release with no SHA256SUMS" \
  install_release "$dest" --version v1.0.3 --allow-unverified

cat >"$work/terminal.py" <<'PY'
import os
import pty
import sys

typed, out, command = sys.argv[1], sys.argv[2], sys.argv[3:]
pid, terminal = pty.fork()
if pid == 0:
    os.execvp(command[0], command)
seen, sent = b"", False
while True:
    try:
        chunk = os.read(terminal, 4096)
    except OSError:
        break
    if not chunk:
        break
    seen += chunk
    if not sent and b"confirm: " in seen:
        os.write(terminal, typed.encode() + b"\n")
        sent = True
_, status = os.waitpid(pid, 0)
with open(out, "wb") as log:
    log.write(seen)
sys.exit(os.waitstatus_to_exitcode(status))
PY

on_terminal() {
  local typed="$1"
  shift
  isolated ER_TEST_HEARD="$work/heard" "$python" "$work/terminal.py" "$typed" "$work/out" \
    "$shell" -c "cat '$root/install.sh' | '$shell' -s -- $*"
}

python="$(command -v python3 || true)"
if [ -n "$python" ]; then
  python="$("$python" -c 'import sys; print(sys.executable)')"
fi

make_storage() {
  storage="$1/easy-review"
  mkdir -p "$storage/v1/repos/acme" "$storage/repos"
  echo keep >"$storage/v1/config.toml"
  echo keep >"$storage/v1/agents.toml"
  echo keep >"$storage/v1/config.toml.invalid-17"
  echo gone >"$storage/v1/.legacy-root-noticed"
}

data_home="$work/home/.local/share"
mkdir -p "$work/home/.config/er"
make_storage "$data_home"
check "the fallback keeps config when asked" \
  isolated "$shell" "$root/install.sh" --uninstall --yes --keep-config --keep-apps
check "config.toml survives --keep-config" test -f "$storage/v1/config.toml"
check "agents.toml survives --keep-config" test -f "$storage/v1/agents.toml"
check "a config backup survives --keep-config" test -f "$storage/v1/config.toml.invalid-17"
check "the old config directory survives --keep-config" test -d "$work/home/.config/er"
check "review data goes with --keep-config" test ! -e "$storage/v1/repos"
check "old review data goes with --keep-config" test ! -e "$storage/repos"
check "dotfiles go with --keep-config" test ! -e "$storage/v1/.legacy-root-noticed"
check "a full uninstall runs" \
  isolated "$shell" "$root/install.sh" --uninstall --yes --keep-apps
check "a full uninstall removes the storage" test ! -e "$storage"

if [ -n "$python" ]; then
  make_storage "$data_home"
  check "a piped uninstall asks on the terminal" on_terminal uninstall --uninstall --keep-apps
  check "a confirmed piped uninstall removes the storage" test ! -e "$storage"
  make_storage "$data_home"
  on_terminal no --uninstall --keep-apps || true
  check "a declined piped uninstall removes nothing" test -f "$storage/v1/config.toml"

  cat >"$work/bin/er" <<'SH'
#!/bin/sh
printf 'Type uninstall to confirm: '
read -r answer
printf '%s|%s' "$*" "$answer" >"$ER_TEST_HEARD"
SH
  chmod +x "$work/bin/er"
  on_terminal uninstall --uninstall --keep-data || true
  check "a piped uninstall hands er the typed answer" \
    test "$(cat "$work/heard" 2>/dev/null)" = "uninstall --keep-data|uninstall"
  if "$python" - "$root/install.sh" "$work" "$shell" <<'PY'
import os
import subprocess
import sys

script, work, shell = sys.argv[1:]
env = {"HOME": work + "/home", "PATH": work + "/bin:/usr/bin:/bin", "ER_TEST_HEARD": work + "/heard-none"}
with open(script, "rb") as source:
    ran = subprocess.run(
        [shell, "-s", "--", "--uninstall"], input=source.read(), env=env,
        capture_output=True, start_new_session=True,
    )
refused = ran.returncode != 0 and b"--yes" in ran.stderr
sys.exit(0 if refused and not os.path.exists(work + "/heard-none") else 1)
PY
  then
    pass "a piped uninstall with no terminal asks for --yes"
  else
    flunk "a piped uninstall with no terminal did not ask for --yes"
  fi
  rm -f "$work/bin/er"
else
  echo "skip: no python3 for the terminal tests"
fi

if command -v node >/dev/null 2>&1; then
  npm_version="$(node -p "require('$root/npm/er-mcp/package.json').version")"
  check "the npm versions check passes on the packages' own version" \
    "$root/scripts/npm-versions-check.sh" "$npm_version"
  if "$root/scripts/npm-versions-check.sh" "0.0.0-mismatch" >/dev/null; then
    flunk "the npm versions check passed a tag the packages do not carry"
  else
    pass "the npm versions check fails a tag the packages do not carry"
  fi
else
  echo "skip: no node for the npm versions test"
fi

if [ -x /usr/libexec/PlistBuddy ]; then
  APP_PATH="$work/Easy Review.app"
  plist="$APP_PATH/Contents/Info.plist"
  mkdir -p "$APP_PATH/Contents"
  /usr/libexec/PlistBuddy -c "Add :LSRequiresCarbon bool true" "$plist" >/dev/null
  sed -n '/^patch_macos_bundle_plist() {$/,/^}$/p' "$root/scripts/tauri-sign-release.sh" >"$work/patch.sh"
  # shellcheck source=/dev/null
  source "$work/patch.sh"
  check "a signed release patches the plist and asks for a re-sign" patch_macos_bundle_plist
  if /usr/libexec/PlistBuddy -c "Print :LSRequiresCarbon" "$plist" >/dev/null 2>&1; then
    flunk "LSRequiresCarbon is still in Info.plist"
  else
    pass "LSRequiresCarbon is gone from Info.plist"
  fi
else
  echo "skip: no PlistBuddy for the plist test"
fi

mkdir -p "$work/notary/bin"
cat >"$work/notary/bin/xcrun" <<'SH'
#!/usr/bin/env bash
printf '%s\n' "$@" >"$ER_TEST_ARGV"
SH
chmod +x "$work/notary/bin/xcrun"
printf 'key' >"$work/notary/key.p8"
for name in resolve_team_id choose_notarization_credentials notarytool_submit; do
  sed -n "/^$name() {\$/,/^}\$/p" "$root/scripts/tauri-sign-release.sh"
done >"$work/notary/functions.sh"

notarize_with() {
  env -i PATH="$work/notary/bin:/usr/bin:/bin" ER_TEST_ARGV="$work/notary/argv" \
    ER_SKIP_NOTARIZE=0 APPLE_TEAM_ID=TEAM0000 "$@" "$shell" -c '
      set -euo pipefail
      source "$1"
      choose_notarization_credentials
      notarytool_submit /tmp/app.zip
      printf "%s|%s|%s\n" "$NOTARIZE_WITH" "${APPLE_PASSWORD-unset}" "${APPLE_ID-unset}" >>"$ER_TEST_ARGV"
    ' _ "$work/notary/functions.sh" 2>/dev/null
}
argv_has() { grep -qxF -- "$1" "$work/notary/argv"; }
argv_lacks() { ! grep -qF -- "$1" "$work/notary/argv"; }

check "a keychain profile notarizes" notarize_with APPLE_KEYCHAIN_PROFILE=er-notary \
  APPLE_ID=dev@northwind.test APPLE_PASSWORD=app-specific-secret
check "a keychain profile is passed by name" argv_has er-notary
check "a keychain profile keeps the password off argv" argv_lacks app-specific-secret
check "a keychain profile hides the Apple ID from the build" argv_has "keychain-profile|unset|unset"

check "an API key notarizes" notarize_with APPLE_API_KEY=KEY0000 APPLE_API_ISSUER=issuer-0 \
  APPLE_API_KEY_PATH="$work/notary/key.p8" APPLE_ID=dev@northwind.test APPLE_PASSWORD=app-specific-secret
check "an API key is passed as its file" argv_has "$work/notary/key.p8"
check "an API key keeps the password off argv" argv_lacks app-specific-secret
check "an API key hides the Apple ID from the build" argv_has "api-key|unset|unset"

if notarize_with APPLE_API_KEY=KEY0000 APPLE_API_ISSUER=issuer-0 APPLE_API_KEY_PATH="$work/notary/empty.p8"; then
  flunk "an API key with no key file notarized"
else
  pass "an API key with no key file is refused"
fi
if notarize_with; then
  flunk "a build with no notarization credentials went ahead"
else
  pass "a build with no notarization credentials is refused"
fi

if command -v ruby >/dev/null 2>&1; then
  cat >"$work/workflow.rb" <<'RB'
require "yaml"
workflow = YAML.load_file(ARGV[0])
faults = []
allowed = { "contents" => "release", "id-token" => "npm" }
allowed.each do |scope, _|
  faults << "every job gets #{scope}: write" if workflow.fetch("permissions", {})[scope] == "write"
end
workflow["jobs"].each do |name, job|
  job.fetch("permissions", {}).each do |scope, access|
    faults << "#{name} has #{scope}: write" if access == "write" && allowed[scope] != name
  end
  job.fetch("env", {}).each do |key, value|
    whole = value.to_s[/\A\$\{\{\s*secrets\.\w+\s*\}\}\z/]
    faults << "#{name} gives every step #{key}" if whole
  end
  [job, *job.fetch("steps", [])].map { |each| each["uses"] }.compact.each do |action|
    pinned = action.start_with?("./") || action.match?(/@\h{40}\z/)
    faults << "#{name} uses #{action}, which is not a commit" unless pinned
  end
  job.fetch("steps", []).each do |step|
    next unless step["uses"]
    faults << "#{name} gives #{step["uses"]} a secret" if step.to_s.include?("secrets.")
  end
end
workflow["jobs"]["build-desktop"].fetch("steps", []).each do |step|
  faults << "build-desktop hands #{step["name"]} the Apple ID password" if step.fetch("env", {}).key?("APPLE_PASSWORD")
end
{ "release" => "contents", "npm" => "id-token" }.each do |job, scope|
  given = workflow["jobs"][job].fetch("permissions", workflow.fetch("permissions", {}))
  faults << "#{job} lacks #{scope}: write" unless given[scope] == "write"
  faults << "#{job} cannot check out" unless %w[read write].include?(given["contents"])
end
checker, _ = workflow["jobs"].find do |_, job|
  job.fetch("steps", []).any? { |step| step["run"].to_s.include?("scripts/npm-versions-check.sh") }
end
if checker.nil? || checker == "npm"
  faults << "no job before the build checks the npm versions"
else
  %w[build build-desktop].each do |name|
    faults << "#{name} does not wait for #{checker}" unless Array(workflow["jobs"][name]["needs"]).include?(checker)
  end
end
puts faults
exit faults.empty? ? 0 : 1
RB
  check "release.yml pins its actions and gives each job only the rights and secrets it uses" \
    ruby "$work/workflow.rb" "$root/.github/workflows/release.yml"

  cat >"$work/ci.rb" <<'RB'
require "yaml"
jobs = YAML.load_file(ARGV[0])["jobs"]
faults = []
inputs = %w[install.sh scripts/release-tests.sh scripts/npm-versions-check.sh scripts/tauri-sign-release.sh .github/workflows/release.yml]
steps = jobs["changes"]["steps"]
filters = YAML.safe_load(steps.find { |step| step["id"] == "filter" }["with"]["filters"], aliases: true)
name, job = jobs.find do |_, each|
  each.fetch("steps", []).any? { |step| step["run"].to_s.include?("scripts/release-tests.sh") }
end
if job
  output = job["if"].to_s[/\Aneeds\.changes\.outputs\.(\w+) == 'true'\z/, 1]
  faults << "#{name} waits on no output of the changes job" unless jobs["changes"]["outputs"].key?(output)
  unwatched = inputs - filters.fetch(output, []).flatten
  faults << "a change to #{unwatched.join(", ")} does not start #{name}" unless unwatched.empty?
  systems = job.dig("strategy", "matrix", "os") || [job["runs-on"]]
  %w[ubuntu macos].each do |os|
    faults << "#{name} does not run on #{os}" unless systems.any? { |each| each.start_with?(os) }
  end
else
  faults << "no CI job runs scripts/release-tests.sh"
end
puts faults
exit faults.empty? ? 0 : 1
RB
  check "CI runs these tests when a file they read changes" \
    ruby "$work/ci.rb" "$root/.github/workflows/ci.yml"

  cat >"$work/ci-pins.rb" <<'RB'
require "yaml"
workflow = YAML.load_file(ARGV[0])
composite = YAML.load_file(ARGV[1])
faults = []
faults << "ci.yml does not default every job to contents: read" unless workflow["permissions"] == { "contents" => "read" }
pushed = workflow.dig(true, "push", "branches") || workflow.dig("on", "push", "branches") || []
faults << "a push to staging does not run the full CI" unless pushed.include?("staging")
steps = workflow["jobs"].flat_map { |_, job| job.fetch("steps", []) } + composite.dig("runs", "steps")
steps.map { |step| step["uses"] }.compact.each do |action|
  pinned = action.start_with?("./") || action.match?(/@\h{40}\z/)
  faults << "#{action} is not pinned to a commit" unless pinned
end
puts faults
exit faults.empty? ? 0 : 1
RB
  check "CI pins its actions, reads only, and runs in full on a push to staging" \
    ruby "$work/ci-pins.rb" "$root/.github/workflows/ci.yml" "$root/.github/actions/tauri-linux-deps/action.yml"

  cat >"$work/apt-steps.rb" <<'RB'
require "yaml"
steps = YAML.load_file(ARGV[0]).dig("runs", "steps")
dir = ARGV[1]
cache = steps.find { |step| step["uses"].to_s.include?("cache-apt-pkgs-action") }
File.write("#{dir}/key.sh", steps.find { |step| step["id"] == "key" }["run"])
File.write("#{dir}/fallback.sh", steps.last["run"])
File.write("#{dir}/cache-with", "#{cache["with"]["packages"]}|#{cache["with"]["version"]}")
RB
  apt_dir="$work/apt"
  mkdir -p "$apt_dir/bin"
  check "the composite action's apt steps can be read" \
    ruby "$work/apt-steps.rb" "$root/.github/actions/tauri-linux-deps/action.yml" "$apt_dir"
  cat >"$apt_dir/bin/sudo" <<'SH'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$APT_LOG"
SH
  cat >"$apt_dir/bin/pkg-config" <<'SH'
#!/usr/bin/env bash
[ -z "${STILL_MISSING:-}" ] && [ -s "$APT_LOG" ]
SH
  chmod +x "$apt_dir/bin/sudo" "$apt_dir/bin/pkg-config"
  apt_keys_on_image_and_packages() {
    [ "$(cat "$apt_dir/cache-with")" = '${{ steps.key.outputs.packages }}|${{ steps.key.outputs.image }}' ] || return 1
    : >"$apt_dir/out"
    GITHUB_OUTPUT="$apt_dir/out" ImageOS=ubuntu24 ImageVersion=20261220.1 "$shell" "$apt_dir/key.sh" || return 1
    grep -qx 'image=ubuntu24-20261220.1' "$apt_dir/out" && grep -q '^packages=.*libwebkit2gtk-4.1-dev' "$apt_dir/out"
  }
  check "the apt cache is keyed on the runner image and the package list" apt_keys_on_image_and_packages
  apt_installs_on_an_empty_cache() {
    local packages
    packages="$(sed -n 's/^packages=//p' "$apt_dir/out")"
    : >"$apt_dir/log"
    PATH="$apt_dir/bin:$PATH" APT_LOG="$apt_dir/log" PACKAGES="$packages" "$shell" -e "$apt_dir/fallback.sh" >/dev/null || return 1
    [ "$(cat "$apt_dir/log")" = "apt-get install -y -qq --no-install-recommends $packages" ]
  }
  check "an empty apt cache falls back to installing the same packages" apt_installs_on_an_empty_cache
  apt_skips_install_on_a_hit() {
    printf 'restored\n' >"$apt_dir/log"
    PATH="$apt_dir/bin:$PATH" APT_LOG="$apt_dir/log" PACKAGES="x" "$shell" -e "$apt_dir/fallback.sh" >/dev/null || return 1
    [ "$(cat "$apt_dir/log")" = "restored" ]
  }
  check "a restored apt cache installs nothing" apt_skips_install_on_a_hit
  apt_reports_libraries_still_missing() {
    : >"$apt_dir/log"
    local output
    if output="$(PATH="$apt_dir/bin:$PATH" APT_LOG="$apt_dir/log" PACKAGES="x" STILL_MISSING=1 "$shell" -e "$apt_dir/fallback.sh" 2>&1)"; then
      return 1
    fi
    printf '%s\n' "$output" | grep -q '^::error::'
  }
  check "an install that leaves the libraries missing fails with an error" apt_reports_libraries_still_missing

  cat >"$work/herdr.rb" <<'RB'
require "yaml"
job = YAML.load_file(ARGV[0])["jobs"]["herdr-plugin"]
rows = job.dig("strategy", "matrix", "include") || []
mac = rows.find { |row| row["os"].to_s.start_with?("macos") }
faults = []
faults << "the herdr plugin tests do not run on macOS" unless mac && job["runs-on"] == "${{ matrix.os }}"
faults << "the macOS herdr run does not use /bin/bash 3" unless mac && mac["bash"] == "/bin/bash" && mac["bash_major"].to_s == "3"
env = job["steps"].find { |step| step["run"].to_s.include?("npm test") }&.fetch("env", {}) || {}
faults << "the herdr test step does not pass the bash to the tests" unless env["HERDR_TEST_BASH"] == "${{ matrix.bash }}" && env["HERDR_TEST_BASH_MAJOR"] == "${{ matrix.bash_major }}"
puts faults
exit faults.empty? ? 0 : 1
RB
  check "CI runs the herdr plugin tests under macOS's /bin/bash 3.2" \
    ruby "$work/herdr.rb" "$root/.github/workflows/ci.yml"
else
  echo "skip: no ruby for the workflow test"
fi

if [ "$failures" -gt 0 ]; then
  echo "$failures failed"
  exit 1
fi
echo "all passed"

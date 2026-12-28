# In-app updates: signed updater for the desktop, checksummed self-replace for the TUI

_Area: tooling._

Both front ends notice a newer GitHub release and install it themselves. They use different mechanisms because they ship differently. The desktop is a notarized `.app` that a running process cannot safely overwrite piece by piece. The TUI is one static binary that a rename can swap in a single step.

The desktop uses `tauri-plugin-updater`. The release carries `latest.json` and a `.app.tar.gz` signed with a minisign key. The plugin verifies the archive against the public key compiled into the app, replaces the bundle and relaunches. `scripts/tauri-sign-release.sh` builds that archive itself, after re-signing and stapling. Tauri's `createUpdaterArtifacts` stays off: the bundler archives the `.app` before the script's plist fix and staple, so the update would ship a bundle that differs from the one Apple notarized.

The TUI's `er update` downloads `er-<triple>.tar.gz`, checks it against the release's `SHA256SUMS`, runs it once with `--version`, and renames it over the running executable from a temp file in the same directory. The trial run is there because a build can need a newer glibc than the machine has, and an `er` that cannot start cannot update itself back. `install.sh` makes the same two checks, and installs a release from before `SHA256SUMS` only with `--allow-unverified`. `er update` refuses a binary under `~/.cargo/bin` or a `target/` dir, because replacing a source build with a release binary would silently discard the user's build. It also refuses a platform the release has no archive for. The TUI cannot be clicked (no mouse capture), so the in-app part is a status-bar hint that names the command. Where `er update` would refuse, the TUI skips the check entirely: no hint, and no request to GitHub.

Each front end does its own fetching. ADR 0026 keeps the shared crates free of an HTTP client, and release assets are anonymous public downloads that a user without `gh auth` should still get. `er-core` holds only the decisions (version order, asset naming, checksum match, the atomic swap) in `crates/er-core/src/release_update.rs`.

## Considered Options

- **Desktop: mount the DMG and copy the `.app` over.** No new secret, but the only integrity check is Gatekeeper's, and a copy interrupted halfway leaves a broken bundle in `/Applications`. Rejected.
- **TUI: sign with the same minisign key.** Stronger than a checksum served from the same release, but it adds a verifier to the TUI for an attacker who would already need write access to the GitHub release. A checksum catches truncation and CDN corruption, which are the realistic failures. It can be upgraded later without changing the flow.

## Consequences

- The updater private key cannot be rotated without a manual reinstall. Builds trust only the public key they shipped with, so a lost key strands every desktop on its current version.
- Desktop builds from before this change have no updater. Their pill still opens the release page, and their first update is a manual download.
- A release whose desktop job fails publishes no `latest.json`. Clicking the pill then shows "Update failed — open release", and a second click opens the release page.
- The release check uses GitHub's anonymous API (60 requests/hour per IP). The TUI caches the answer for six hours in managed storage, and the desktop caches it in memory for one hour.

## Choices that would surprise a reader

- **The updater private key never reaches `cargo tauri build`.** `scripts/tauri-sign-release.sh` reads it, unsets it, and passes it only to the signer. Anyone holding it can ship an update every installed desktop accepts, and the npm scripts and `build.rs` files under the build would inherit it from the environment.
- **The signed archive's key ID is checked against the pubkey in `tauri.conf.json`.** Signing succeeds with any key, but installed apps reject every key except the pubkey's; v0.5.9 and v0.5.10 shipped with a pubkey nobody signed with. The key ID is decoded from the base64 of minisign's text form, whose second line holds it little-endian at bytes 2–10.
- **The updater archive is built after the DMG, and its failure is never fatal.** A bad updater key must not cost the release its DMG; the release then ships no `latest.json`.
- **The archive is built with `COPYFILE_DISABLE=1` and the signer runs with stdin closed.** macOS would otherwise add `._` resource-fork entries, and a key missing its password must fail rather than wait on a prompt. The function returns explicitly because its caller runs it under `||`, which suspends errexit.
- **The TUI's trial run retries a busy staged binary.** The update writes the new binary beside the old one and runs it once before the swap. The TUI is multithreaded, so a fork on another thread can briefly inherit the staged file's write descriptor, and the exec then fails with "text file busy" although the download is good. The trial run retries that one error a bounded number of times (`BUSY_TRIES`, a short pause apart), so the wait is bounded; every other failure keeps the installed binary at once. The retry looks removable and is not.

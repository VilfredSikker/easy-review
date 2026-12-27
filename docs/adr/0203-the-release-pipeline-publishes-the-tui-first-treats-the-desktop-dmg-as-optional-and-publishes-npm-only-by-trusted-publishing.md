# The release pipeline publishes the TUI first, treats the desktop DMG as optional, and publishes npm only by trusted publishing

_Area: tooling._

`.github/workflows/release.yml` runs on a `v*` tag. It checks the versions, builds the TUI and `er-mcp` for each target, builds a signed and notarized desktop DMG on macOS (ADR 0088), creates the GitHub release with the in-app updater's files (ADR 0043), and, when the repository variable `PUBLISH_NPM` is `true`, publishes the npm packages.

## Decision

- **Versions are checked before anything is built.** The first job fails when `Cargo.toml` or `tauri.conf.json` differs from the tag, since both updaters compare the tag with the compiled version, and a missed bump would install the update and then offer it again forever. With `PUBLISH_NPM` on, the same job runs `scripts/npm-versions-check.sh`, and the npm job runs it again before publishing: each package's version and the launcher's `optionalDependencies` pins must equal the tag. A pin that names a version that does not exist makes npm skip the platform package silently, and the launcher has no download to fall back to.
- **`er-mcp` ships only through npm.** Its binary is an artifact for the npm job's platform packages and never a release asset.
- **The desktop DMG must not take the release down.** `build-desktop` is `continue-on-error`, and the release job downloads its artifacts with `continue-on-error`, so a signing failure (an expired certificate, a notary outage) still publishes the TUI binaries. Every signing step is gated on the certificate secret being present, so a fork or a missing secret does not spend a long build to die at `codesign`.
- **The signing identity lives in a throwaway keychain.** A fresh runner's keychain is empty, so the job imports the Developer ID certificate into a keychain under `RUNNER_TEMP`. It sets the key partition list, or `codesign` waits on a prompt nobody answers, and makes that keychain the only one in the user search list so `security find-identity` sees it. That is safe because nothing else on the runner signs. The keychain is removed when the job ends.
- **`SHA256SUMS` lists every TUI archive,** because `er update` refuses an archive it does not list.
- **`latest.json` is written only when the signed updater archive exists.** A manifest pointing at a missing file would fail every desktop update instead of leaving it on the version it has.
- **npm publishing uses trusted publishing only, with no token path.** It is configured per package on npmjs.com for this repository and workflow. A token secret once expired silently and failed every publish until it was found. Trusted publishing needs npm 11.5.1 or later, so the job upgrades npm first.
- **Release builds are `--locked`,** so a stale `Cargo.lock` fails the build instead of being rewritten in it.

## Consequences

- A release can ship without a DMG or `latest.json`; the desktop updater then stays on the previous version until the next release.
- A tag cut with `PUBLISH_NPM` on while the npm manifests sit at another version fails in its first job, before any build.

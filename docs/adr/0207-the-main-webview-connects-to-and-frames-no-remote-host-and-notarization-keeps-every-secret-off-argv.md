# The main webview connects to and frames no remote host, and notarization keeps every secret off argv

_Area: front-ends._

_Amends ADRs 0088, 0170._

ADR 0170 narrowed the main webview's `img-src` and left `connect-src` and `frame-src` open to any `https:` host. Both were left over from a review browser that ran in an iframe behind a proxy scheme; that browser now runs in child webviews (ADRs 0136, 0148), and nothing in the page fetches or frames a remote host. Separately, `scripts/tauri-sign-release.sh` passed the Apple app-specific password on notarytool's command line, where any process on the machine can read it, and the release workflow did the same on the runner.

## Decision

- **`connect-src` allows only the app, its IPC and the dev server:** `'self'`, `tauri:`, `ipc:`, `http://ipc.localhost`, `http://localhost:*` and `http://127.0.0.1:*`. Every remote read the page shows goes through a backend command, never the page's own `fetch`. GitHub's API is read by the backend through `gh`. The updater plugin checks its endpoint and downloads from Rust. A private image attachment arrives as a `data:` URL from the backend's authenticated fetch (ADR 0026). Avatars and GitHub-hosted images are `img-src`, which ADR 0170 governs.
- **`frame-src` is `'none'`.** The page draws no iframe. The review browser is a child webview, which the main page's CSP does not cover, and a remote page loaded there is governed by its own capability and navigation rules.
- **A host added to the page's reach is a change to this record.** A feature that needs the page itself to call a remote host should go through a backend command first. If it truly cannot, the host is listed here, in the CSP and in the capability tests together.
- **Notarization chooses one credential and hides the rest.** The signing script takes, in order, `APPLE_KEYCHAIN_PROFILE` (`notarytool submit --keychain-profile`), an App Store Connect API key (`APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_PATH`), or `APPLE_ID` with `APPLE_PASSWORD`. It unsets the variables of the paths it did not choose before the build, because Tauri notarizes the `.app` itself from whichever `APPLE_*` set it finds, in an order the script does not control.
- **A keychain profile is the local path, and the script notarizes the app itself.** Tauri cannot notarize from a keychain profile, so on that path the script zips, submits and staples the `.app` after the build, as it already does when it re-signs a patched plist (ADR 0088). The password is stored once with `notarytool store-credentials`, which prompts for it.
- **CI notarizes only with the API key.** The release job writes the key from a secret to a file under `RUNNER_TEMP`, passes its path, and removes it when the job ends. The key's id and issuer on argv are identifiers, not secrets. The job is given no Apple ID password, and `scripts/release-tests.sh` fails if a step of `build-desktop` gets one.

## Consequences

- A future feature that wants the page to call a remote host, or to embed a page in an iframe, fails silently under the CSP until this record and the config change. The capability tests pin both directives, so the change cannot happen by accident.
- The Apple ID path still puts the password on argv. It is kept for a machine that has no profile yet, and the docs and the example env file point to the profile first.
- Until the API-key secrets are set in the repository, a release with the certificate set fails its DMG job. ADR 0203 keeps that from blocking the TUI release.
- CSP and notarization behaviour cannot be exercised off macOS. A signed build is checked on a Mac before release: the review browser, the updater, PR descriptions with images, and sign-in, as `docs/DEVELOPMENT.md` lists.

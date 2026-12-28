# macOS desktop builds pack and sign their own DMG

_Area: tooling._

_Amended by ADR 0207: with a keychain profile the script notarizes the `.app` itself, since Tauri cannot._

Tauri can bundle a DMG and sign the app, but on macOS its DMG step is
unreliable and its output needs fixing after the bundle is built.
`scripts/tauri-build.sh` (local builds) and `scripts/tauri-sign-release.sh`
(signed releases) therefore ask Tauri for the `.app` only, patch it, and pack
the DMG themselves with `hdiutil`. The updater archive is ADR 0043.

## Choices that would surprise a reader

- **Tauri builds the `.app` only.** Its `create-dmg` path often fails during the
  compress step with `hdiutil convert: Resource temporarily unavailable`. With
  the `APPLE_*` environment set, Tauri still signs and notarizes the `.app`.
- **`gen/schemas` is wiped before every desktop build.** The ACL manifests live
  in gitignored `gen/`, and `build.rs` must re-embed permission changes from
  `permissions/*.toml` instead of reusing a stale manifest.
- **The `LSRequiresCarbon` key is deleted from the generated `Info.plist`.**
  Tauri emits this legacy key, and on modern macOS it can abort the app during
  AppKit registration, before any log starts.
- **A release whose plist was patched is re-signed and re-notarized.** Editing
  `Info.plist` invalidates the signature Tauri applied.
- **Local builds are ad-hoc signed; release builds never are.** A fully
  unsigned, quarantined app gets Gatekeeper's "damaged" dialog with no override,
  and a local unsigned install often does nothing on double-click. Ad-hoc
  signing and clearing quarantine turn that into the "can't verify developer"
  prompt that right-click → Open gets past. In a release, the DMG staging copy
  uses `ditto` and the install only clears quarantine, because an ad-hoc
  signature would replace the Developer ID one.
- **After opening the DMG the local build opens the mounted volume itself.**
  `open` on an already-mounted DMG does nothing, so Finder would not show the
  install window.

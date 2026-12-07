# Releasing

Pushing a `v*` tag (e.g. `v0.3.0`) runs `.github/workflows/release.yml`.
It builds the Windows, macOS and Linux installers, writes
`SHA256SUMS.txt`, signs every file with minisign, and publishes the
GitHub release.

## Before tagging

1. Bump `version` in the workspace `Cargo.toml`.
2. Move CHANGELOG's `[Unreleased]` entries under the new version and date.
3. Add a `<release>` entry to
   `flatpak/io.github.AbyssalOath.abyssal_thread.metainfo.xml` if you
   publish on Flathub.
4. Commit, tag and push: `git tag v0.3.0 && git push origin master v0.3.0`.

## The update signing key (one-time setup)

The in-app updater opens a download only if it carries a valid minisign
signature from this project's key (see `crates/app/src/update.rs`). Until
the key below exists, releases go out unsigned and the updater offers only
the release page.

1. Install minisign: `sudo dnf install minisign` (Fedora), `brew install
   minisign` (macOS), or `sudo apt install minisign` (Debian/Ubuntu).
2. Make a key pair without a password; the GitHub secret store protects it
   instead:

   ```bash
   minisign -G -W -p crates/app/update-signing.pub -s ~/abyssal-thread-minisign.key
   ```

   This overwrites the placeholder in `crates/app/update-signing.pub` with
   the public key. Commit that file.
3. In GitHub: **Settings > Secrets and variables > Actions > New repository
   secret**. Name it `MINISIGN_SECRET_KEY` and paste in the **whole**
   contents of `~/abyssal-thread-minisign.key` (both lines).
4. Keep `~/abyssal-thread-minisign.key` somewhere safe and private, like a
   password manager, then delete the loose copy. Never commit it.

The release job refuses to run with only one half of the pair. After
signing, it checks each signature against the committed public key, so a
mismatched secret fails the release instead of shipping updates nobody can
install.

**Losing or replacing the key:** builds already out there only trust the
old key, so they won't auto-install releases signed with a new one. They
fall back to the release page, and people update by hand once. Then the
new key takes over.

## Flathub

See [`flatpak/README.md`](../flatpak/README.md). Flathub builds from its
own copy of the manifest, so each release means bumping the tag and commit
in that copy (Flathub's bot can open the pull request for you).

## Code signing

The Windows and macOS installers aren't code-signed (see
[INSTALLING.md](INSTALLING.md) for what users see instead). If that
changes:

- **Windows:** [SignPath Foundation](https://signpath.org/) signs
  open-source projects for free once approved. Paid options are Azure
  Trusted Signing or a code-signing certificate.
- **macOS:** an Apple Developer Program membership ($99 a year) gives a
  Developer ID certificate. Sign the app and send it to Apple's notary
  service (`xcrun notarytool`) from the release job.

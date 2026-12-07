# Flatpak / Flathub

These files package Abyssal Thread as a Flatpak for
[Flathub](https://flathub.org), the main Linux app store:

| File | What it is |
|---|---|
| `io.github.AbyssalOath.abyssal_thread.yml` | Build recipe (runtime, permissions, build steps) |
| `io.github.AbyssalOath.abyssal_thread.desktop` | Menu entry |
| `io.github.AbyssalOath.abyssal_thread.metainfo.xml` | Store listing: description, links, releases |
| `update-cargo-sources.sh` | Regenerates `cargo-sources.json` (every crate, for the offline build) |

The Flatpak build turns off the in-app updater
(`ABYSSAL_THREAD_NO_SELF_UPDATE`), since Flathub delivers updates, and
asks for no network access.

## Build it locally

```bash
sudo dnf install flatpak-builder        # or your distro's package
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
pip install --user aiohttp toml
flatpak/update-cargo-sources.sh
flatpak-builder --user --install --install-deps-from=flathub --force-clean \
  flatpak-build flatpak/io.github.AbyssalOath.abyssal_thread.yml
flatpak run io.github.AbyssalOath.abyssal_thread
```

## Submitting to Flathub (free)

1. **Add a screenshot.** Flathub requires at least one PNG. Put it in the
   repo and fill in the `<screenshots>` block in the metainfo file, which
   is commented out until then.
2. **Point the manifest at a release.** In the `sources` list, replace the
   `type: dir` entry with the commented-out `type: git` one, using the
   release tag and its full commit hash.
3. **Regenerate** `cargo-sources.json` for that release's `Cargo.lock`.
4. **Check it** with Flathub's linter:
   `flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest flatpak/io.github.AbyssalOath.abyssal_thread.yml`
   (install it first with `flatpak install flathub org.flatpak.Builder`).
5. **Open a pull request** against the `new-pr` branch of
   [github.com/flathub/flathub](https://github.com/flathub/flathub), adding
   the manifest and `cargo-sources.json`. Follow their
   [submission guide](https://docs.flathub.org/docs/for-app-authors/submission).
   Reviewers may ask for changes, which usually takes days to a couple of
   weeks.
6. Once accepted, Flathub creates a repo for the app. Later releases are a
   pull request there that bumps the tag, commit and `cargo-sources.json`.

The app ID `io.github.AbyssalOath.abyssal_thread` ties the listing to the
GitHub account. Flathub replaces the `-` in the repo name with `_`. To get
the "verified" badge, follow Flathub's verification steps for `io.github`
IDs once the app is listed.

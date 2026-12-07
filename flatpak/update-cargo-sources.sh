#!/usr/bin/env bash
# Regenerates flatpak/cargo-sources.json from Cargo.lock: the list of
# every crate the Flatpak build downloads ahead of time (Flathub builds
# run with no network). Run it after any dependency change, and commit
# the result.
#
# Needs python3 with aiohttp and toml (or tomlkit):
#   pip install --user aiohttp toml
set -euo pipefail
cd "$(dirname "$0")"
gen=flatpak-cargo-generator.py
if [ ! -f "$gen" ]; then
  curl -fsSLo "$gen" \
    https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/master/cargo/flatpak-cargo-generator.py
fi
python3 "$gen" ../Cargo.lock -o cargo-sources.json
echo "wrote flatpak/cargo-sources.json"

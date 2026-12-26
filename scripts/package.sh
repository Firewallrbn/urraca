#!/usr/bin/env bash
# Makes what is published in a release: a disk image with the app, and its checksum.
#   scripts/package.sh      leaves dist/UI-Place-<version>-<chip>.dmg and .sha256
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
"$root/scripts/bundle-macos.sh" --app-only
app="$root/dist/UI Place.app"
version="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")"
name="UI-Place-$version-$(uname -m).dmg"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
ditto "$app" "$tmp/image/UI Place.app"
ln -s /Applications "$tmp/image/Applications"
hdiutil create -quiet -ov -format UDZO -volname "UI Place" -srcfolder "$tmp/image" "$root/dist/$name"
hdiutil verify -quiet "$root/dist/$name"
(cd "$root/dist" && shasum -a 256 "$name" > "$name.sha256" && cat "$name.sha256")

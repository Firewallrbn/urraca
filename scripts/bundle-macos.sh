#!/usr/bin/env bash
# Builds "dist/UI Place.app", puts `uiplace` in ~/.local/bin and teaches the agents to use it.
#   scripts/bundle-macos.sh            build, package, install the command and the skill
#   scripts/bundle-macos.sh --app-only build and package only
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
app="$root/dist/UI Place.app"
version="$(awk -F'"' '/^\[workspace\.package\]/{p=1} p&&/^version/{print $2; exit}' "$root/Cargo.toml")"

# The oldest macOS it runs on, also for the parts in C.
export MACOSX_DEPLOYMENT_TARGET=13.0
(cd "$root" && cargo build --release --workspace --locked)
bin="${CARGO_TARGET_DIR:-$root/target}/release"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
qlmanage -t -s 1024 -o "$tmp" "$root/assets/icon.svg" >/dev/null 2>&1
mkdir -p "$tmp/icon.iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s "$tmp/icon.svg.png" --out "$tmp/icon.iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$tmp/icon.svg.png" --out "$tmp/icon.iconset/icon_${s}x${s}@2x.png" >/dev/null
done

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
iconutil -c icns "$tmp/icon.iconset" -o "$app/Contents/Resources/icon.icns"
cp "$bin/ui-place" "$bin/uiplace" "$app/Contents/MacOS/"
cp "$root/licenses/DEPENDENCIES.txt" "$app/Contents/Resources/Licenses.txt"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>UI Place</string>
  <key>CFBundleDisplayName</key><string>UI Place</string>
  <key>CFBundleExecutable</key><string>ui-place</string>
  <key>CFBundleIdentifier</key><string>dev.uiplace.app</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
codesign --force --deep -s - "$app"
codesign --verify --deep --strict "$app"
echo "$app"

if [[ "${1:-}" != "--app-only" ]]; then
  mkdir -p "$HOME/.local/bin"
  install -m 755 "$bin/uiplace" "$HOME/.local/bin/uiplace"
  echo "$HOME/.local/bin/uiplace"
  "$HOME/.local/bin/uiplace" install-skill \
    || echo "No agent was taught. After installing one, run: uiplace install-skill"
  case ":$PATH:" in
    *":$HOME/.local/bin:"*) ;;
    *) echo "~/.local/bin is not in your PATH. Add this to ~/.zshrc: export PATH=\"\$HOME/.local/bin:\$PATH\"" ;;
  esac
fi

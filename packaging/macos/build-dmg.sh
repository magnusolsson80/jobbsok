#!/usr/bin/env bash
# macOS: builds Jobbsok.app and a .dmg from target/release/jobbsok. Run on macOS (needs iconutil, hdiutil, codesign).
# The app is signed ad hoc (no Apple developer account): on first start macOS asks you to confirm opening it
# (right-click > Open). With a developer certificate, set CODESIGN_IDENTITY and notarize the result.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"; cd "$root"
ver="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)"
arch="${ARCH:-$(uname -m)}"
bin="${BIN:-target/release/jobbsok}"
[[ -x "$bin" ]] || { echo "Build first: cargo build --release -p jobbsok" >&2; exit 1; }
out="$root/dist/macos"; app="$out/Jobbsok.app"; rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/jobbsok"
iconset="$(mktemp -d)/Jobbsok.iconset"; mkdir -p "$iconset"
for n in 16 32 128 256 512; do
  cp "packaging/icons/jobbsok-$n.png" "$iconset/icon_${n}x${n}.png"
  cp "packaging/icons/jobbsok-$((n*2)).png" "$iconset/icon_${n}x${n}@2x.png"
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Jobbsok.icns"
sed "s/@VERSION@/$ver/g" "$here/Info.plist" > "$app/Contents/Info.plist"
codesign --force --deep --sign "${CODESIGN_IDENTITY:--}" "$app"
dmg="$out/Jobbsok-$ver-macos-$arch.dmg"; rm -f "$dmg"
stage="$(mktemp -d)"; cp -R "$app" "$stage/"; ln -s /Applications "$stage/Applications"
hdiutil create -volname "Jobbsök" -srcfolder "$stage" -ov -format UDZO "$dmg" >/dev/null
echo "built $dmg"

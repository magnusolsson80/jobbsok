#!/usr/bin/env bash
# Builds the Linux packages (tar.gz, .deb, .rpm) from target/release/jobbsok.
# Needs: tar, ar/dpkg-deb (for the .deb), rpmbuild (for the .rpm). Missing tools skip that package.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cd "$root"
ID=io.github.magnusolsson80.Jobbsok
ver="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)"
date="$(date +%Y-%m-%d)"
arch_rpm="$(uname -m)"
case "$arch_rpm" in x86_64) arch_deb=amd64 ;; aarch64) arch_deb=arm64 ;; *) arch_deb="$arch_rpm" ;; esac
bin=target/release/jobbsok
[[ -x "$bin" ]] || { echo "Build first: cargo build --release -p jobbsok" >&2; exit 1; }

out="$root/dist/linux"; work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
stage="$work/stage"
install -Dm755 "$bin" "$stage/usr/bin/jobbsok"
install -Dm644 "$root/LICENSE" "$stage/usr/share/licenses/jobbsok/LICENSE"
install -Dm644 "$root/THIRD-PARTY-LICENSES.md" "$stage/usr/share/licenses/jobbsok/THIRD-PARTY-LICENSES.md"
install -Dm644 "$here/$ID.desktop" "$stage/usr/share/applications/$ID.desktop"
sed "s/@VERSION@/$ver/; s/@DATE@/$date/" "$here/$ID.metainfo.xml" > "$work/metainfo.xml"
install -Dm644 "$work/metainfo.xml" "$stage/usr/share/metainfo/$ID.metainfo.xml"
install -Dm644 "$root/packaging/icons/jobbsok.svg" "$stage/usr/share/icons/hicolor/scalable/apps/$ID.svg"
for n in 16 32 48 64 128 256 512; do
  install -Dm644 "$root/packaging/icons/jobbsok-$n.png" "$stage/usr/share/icons/hicolor/${n}x${n}/apps/$ID.png"
done

# The single self-contained file: copy it anywhere and run it.
install -Dm755 "$bin" "$out/jobbsok-$ver-linux-$arch_rpm"
echo "built $out/jobbsok-$ver-linux-$arch_rpm"

# tar.gz: the same tree (binary, desktop file, icons), unpack into /usr/local or /usr
tar -C "$stage" --owner=0 --group=0 -czf "$out/jobbsok-$ver-linux-$arch_rpm.tar.gz" usr
echo "built $out/jobbsok-$ver-linux-$arch_rpm.tar.gz"

# .deb
if command -v dpkg-deb >/dev/null; then
  deb="$work/deb"; cp -a "$stage" "$deb"; mkdir -p "$deb/DEBIAN"
  size_kb=$(du -sk "$stage" | cut -f1)
  cat > "$deb/DEBIAN/control" <<CTRL
Package: jobbsok
Version: $ver
Section: utils
Priority: optional
Architecture: $arch_deb
Maintainer: Magnus Olsson <noreply@invalid>
Installed-Size: $size_kb
Depends: libc6, libfontconfig1
Recommends: libxkbcommon0, libegl1, xdg-utils
Description: Search, rank and follow up jobs with AI help
 Jobbsök searches Platsbanken every day, assesses the ads against your CV and
 helps with letters, tailored CVs, interview preparation, follow-ups and replies
 to employers. The AI features use Claude through the command line with your
 own login. The app never sends anything on your behalf.
CTRL
  dpkg-deb --root-owner-group --build "$deb" "$out/jobbsok_${ver}_${arch_deb}.deb" >/dev/null
  echo "built $out/jobbsok_${ver}_${arch_deb}.deb"
else echo "dpkg-deb not found: skipping .deb"; fi

# .rpm
if command -v rpmbuild >/dev/null; then
  top="$work/rpm"; mkdir -p "$top"/{SOURCES,SPECS,BUILD,RPMS,SRPMS}
  tar -C "$stage" --owner=0 --group=0 -czf "$top/SOURCES/stage.tar.gz" usr
  sed "s/@VERSION@/$ver/g" "$here/jobbsok.spec" > "$top/SPECS/jobbsok.spec"
  rpmbuild --define "_topdir $top" -bb "$top/SPECS/jobbsok.spec" >/dev/null
  cp "$top"/RPMS/*/*.rpm "$out/"
  echo "built $(ls "$top"/RPMS/*/*.rpm | xargs -n1 basename)"
else echo "rpmbuild not found: skipping .rpm"; fi

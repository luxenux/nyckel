#!/usr/bin/env bash
# Turns target/release/nyckel into every Linux download.   usage: package.sh OUT_DIR
# Set VERSION to give the packages another version than the program's, for trying updates.
# Needs nfpm and appimagetool in PATH, and the AppImage runtime's path in RUNTIME.
set -euo pipefail
cd "$(dirname "$0")/../.."; out=$(realpath -m "$1"); mkdir -p "$out"
arch=$(uname -m); case $arch in x86_64) deb=amd64;; aarch64) deb=arm64;; *) echo "no packages for $arch" >&2; exit 1;; esac
VERSION=${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}; export VERSION NFPM_ARCH=$deb
python3 packaging/licenses.py target/THIRD-PARTY.txt
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT

# Packages
nfpm package -f packaging/linux/nfpm.yaml -p deb -t "$out/nyckel_$deb.deb"
nfpm package -f packaging/linux/nfpm.yaml -p rpm -t "$out/nyckel.$arch.rpm"
nfpm package -f packaging/linux/nfpm.yaml -p archlinux -t "$out/nyckel-$arch.pkg.tar.zst"

# A plain archive with an install script
t=$work/nyckel; mkdir -p "$t/icons"; cp target/release/nyckel packaging/linux/{install.sh,nyckel.desktop} LICENSE target/THIRD-PARTY.txt "$t/"; cp assets/icons/* "$t/icons/"
tar -C "$work" --owner=0 --group=0 --sort=name -czf "$out/nyckel-linux-$arch.tar.gz" nyckel

# AppImage. The program only needs libraries that every desktop has, so nothing else goes in.
a=$work/AppDir; mkdir -p "$a/usr/bin" "$a/usr/share/"{applications,metainfo,licenses/nyckel}
cp target/release/nyckel "$a/usr/bin/"; cp packaging/linux/nyckel.desktop "$a/"; cp packaging/linux/nyckel.desktop "$a/usr/share/applications/"; cp packaging/linux/nyckel.metainfo.xml "$a/usr/share/metainfo/io.github.luxenux.nyckel.appdata.xml"; cp LICENSE target/THIRD-PARTY.txt "$a/usr/share/licenses/nyckel/"
# Started by its own name, so system monitors list Nyckel and not "AppRun".
printf '#!/bin/sh\nexec "${APPDIR:-$(dirname "$(readlink -f "$0")")}/usr/bin/nyckel" "$@"\n' > "$a/AppRun"; chmod 755 "$a/AppRun"
cp assets/icons/256.png "$a/nyckel.png"; ln -s nyckel.png "$a/.DirIcon"
for s in 48 128 256 512; do mkdir -p "$a/usr/share/icons/hicolor/${s}x$s/apps"; cp "assets/icons/$s.png" "$a/usr/share/icons/hicolor/${s}x$s/apps/nyckel.png"; done
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=$arch appimagetool --no-appstream --runtime-file "$RUNTIME" "$a" "$out/Nyckel-$arch.AppImage"
ls -l "$out"

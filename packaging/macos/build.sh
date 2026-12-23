#!/usr/bin/env bash
# Makes Nyckel.app for both kinds of Mac and puts it in a disk image.   usage: build.sh OUT_DIR
# Set VERSION to give the app another version than the program's, for trying updates. Needs Python 3.11 or later.
set -euo pipefail
cd "$(dirname "$0")/../.."; mkdir -p "$1"; out=$(cd "$1" && pwd); export MACOSX_DEPLOYMENT_TARGET=11.0
VERSION=${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
for t in aarch64-apple-darwin x86_64-apple-darwin; do rustup target add $t; cargo build --release --locked --features updates --target $t; done
python3 packaging/licenses.py target/THIRD-PARTY.txt
work=$(mktemp -d); app=$work/disk/Nyckel.app/Contents; mkdir -p "$app/MacOS" "$app/Resources"
lipo -create -output "$app/MacOS/nyckel" target/{aarch64,x86_64}-apple-darwin/release/nyckel
cp packaging/macos/nyckel.icns LICENSE target/THIRD-PARTY.txt "$app/Resources/"; sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$app/Info.plist"; plutil -lint "$app/Info.plist"
# Signed without an Apple developer account. Macs with Apple chips refuse to run a program with no signature at all.
codesign --force --sign - --identifier io.github.luxenux.nyckel "$work/disk/Nyckel.app"; codesign --verify --strict --verbose "$work/disk/Nyckel.app"
python3 -m venv "$work/tools"; "$work/tools/bin/pip" install -q --disable-pip-version-check --require-hashes --only-binary :all: -r packaging/macos/disk.txt
for i in 1 2 3; do rm -f "$out/Nyckel.dmg"; "$work/tools/bin/dmgbuild" -s packaging/macos/disk.py -D app="$work/disk/Nyckel.app" Nyckel "$out/Nyckel.dmg" && break; sleep 4; done
ls -l "$out/Nyckel.dmg"

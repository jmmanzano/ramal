#!/bin/sh
# Packs the Apple silicon and Intel builds into one universal ramal.app, then a .dmg (drag
# to Applications) and a .zip of it.
# Usage: packaging/macos/build-app.sh <version> <output name without extension>
# Needs both `cargo build --release --target aarch64-apple-darwin` and
# `--target x86_64-apple-darwin` done first. macOS only (lipo, iconutil, codesign, hdiutil).
set -eu

version="$1"
out="$2"
work="$(mktemp -d)"
app="$work/ramal.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

lipo -create -output "$app/Contents/MacOS/ramal" \
  target/aarch64-apple-darwin/release/ramal \
  target/x86_64-apple-darwin/release/ramal
strip -x "$app/Contents/MacOS/ramal"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

# The icon, every size from the 1024 px macOS one: drawn inside Apple's icon grid, with the
# margin and shadow other apps have (the full-bleed picture looks oversized in the Dock).
iconset="$work/ramal.iconset"
mkdir "$iconset"
for entry in 16x16:16 16x16@2x:32 32x32:32 32x32@2x:64 128x128:128 128x128@2x:256   256x256:256 256x256@2x:512 512x512:512 512x512@2x:1024; do
  name="${entry%%:*}"
  px="${entry##*:}"
  sips -z "$px" "$px" assets/app-icon/ramal-macos-1024.png --out "$iconset/icon_$name.png" >/dev/null
done
iconutil -c icns -o "$app/Contents/Resources/ramal.icns" "$iconset"

cp README.md README.en.md ATTRIBUTION.md LICENSE-MIT LICENSE-APACHE "$app/Contents/Resources/"
mkdir -p "$app/Contents/Resources/docs"
cp docs/manual-usuario.md docs/modo-empresa.md "$app/Contents/Resources/docs/"
mkdir "$app/Contents/Resources/Licenses"
cp assets/fonts/OFL-Inter.txt assets/fonts/OFL-JetBrainsMono.txt assets/icons/LICENSE-lucide.txt \
  "$app/Contents/Resources/Licenses/"

# Not notarized: an ad-hoc signature, which Apple silicon needs to run the program at all.
codesign --force --deep --sign - "$app"
codesign --verify --strict "$app"

ditto -c -k --keepParent "$app" "$out.zip"

dmg="$work/dmg"
mkdir "$dmg"
cp -R "$app" "$dmg/"
ln -s /Applications "$dmg/Applications"
hdiutil create -volname ramal -srcfolder "$dmg" -ov -format UDZO "$out.dmg"

#!/bin/sh
# Packs target/release/ramal into an AppImage: one file that runs on most Linux distributions.
# Usage: packaging/linux/build-appimage.sh <output.AppImage>
# Needs appimagetool on PATH (the release workflow downloads it).
set -eu

out="$1"
app="$(mktemp -d)/ramal.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/256x256/apps"

cp target/release/ramal "$app/usr/bin/ramal"
strip "$app/usr/bin/ramal"
cp packaging/ramal.desktop "$app/usr/share/applications/ramal.desktop"
cp assets/app-icon/ramal-256.png "$app/usr/share/icons/hicolor/256x256/apps/ramal.png"

# What appimagetool looks for at the top of the AppDir.
cp packaging/ramal.desktop "$app/ramal.desktop"
cp assets/app-icon/ramal-256.png "$app/ramal.png"
ln -s ramal.png "$app/.DirIcon"
cat > "$app/AppRun" <<'EOF'
#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/ramal" "$@"
EOF
chmod +x "$app/AppRun"

ARCH=x86_64 appimagetool "$app" "$out"

#!/bin/sh
# Builds "PC Aquarium.app" (macOS) into target/release/. Usage: tools/make_app.sh [--install]
# The app starts as a live wallpaper; the 🐠 menu bar item switches modes and quits.
set -eu
cd "$(dirname "$0")/.."
cargo build --release

APP="target/release/PC Aquarium.app"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/pc-aquarium "$APP/Contents/MacOS/pc-aquarium"

# The bundle's executable is a tiny launcher so the app opens in wallpaper mode.
cat > "$APP/Contents/MacOS/launcher" <<'EOF'
#!/bin/sh
exec "$(dirname "$0")/pc-aquarium" --wallpaper "$@"
EOF
chmod +x "$APP/Contents/MacOS/launcher"

ICONSET=$(mktemp -d)/AppIcon.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s media/icon.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) media/icon.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>PC Aquarium</string>
  <key>CFBundleDisplayName</key><string>PC Aquarium</string>
  <key>CFBundleIdentifier</key><string>com.github.pc-aquarium</string>
  <key>CFBundleExecutable</key><string>launcher</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$APP"
echo "built: $APP"

if [ "${1:-}" = "--install" ]; then
  rm -rf "/Applications/PC Aquarium.app"
  cp -R "$APP" /Applications/
  echo "installed: /Applications/PC Aquarium.app"
fi

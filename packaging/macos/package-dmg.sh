#!/usr/bin/env bash
set -euo pipefail

TAG="${1:?Usage: package-dmg.sh <tag> <arch> <binary_path>}"
ARCH="${2:?Missing arch (arm64 or x64)}"
BIN_PATH="${3:?Missing binary path}"
VER="${TAG#v}"

DIST_DIR="dist"
STAGE_DIR="$DIST_DIR/macos-stage-$ARCH"
APP_BUNDLE="$STAGE_DIR/Simage.app"
CONTENTS="$APP_BUNDLE/Contents"

rm -rf "$STAGE_DIR"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources" "$DIST_DIR"

cp "$BIN_PATH" "$CONTENTS/MacOS/simage"
chmod +x "$CONTENTS/MacOS/simage"

# Generate .icns from assets/simage.png if available
if [ -f "assets/simage.png" ] && command -v iconutil >/dev/null 2>&1; then
  ICONSET="$STAGE_DIR/Simage.iconset"
  mkdir -p "$ICONSET"
  for sz in 16 32 64 128 256 512; do
    sips -z "$sz" "$sz" assets/simage.png --out "$ICONSET/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    sips -z "$sz2" "$sz2" assets/simage.png --out "$ICONSET/icon_${sz}x${sz}@2x.png" >/dev/null
  done
  iconutil -c icns "$ICONSET" -o "$CONTENTS/Resources/Simage.icns"
  rm -rf "$ICONSET"
fi

cat > "$CONTENTS/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Simage</string>
  <key>CFBundleDisplayName</key>
  <string>Simage</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.lovebai.simage</string>
  <key>CFBundleVersion</key>
  <string>${VER}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VER}</string>
  <key>CFBundleExecutable</key>
  <string>simage</string>
  <key>CFBundleIconFile</key>
  <string>Simage</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Image</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.image</string>
        <string>public.svg-image</string>
        <string>public.heic</string>
        <string>public.avif</string>
        <string>public.camera-raw-image</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
EOF

# Portable tarball
tar -czf "$DIST_DIR/Simage-$TAG-macos-$ARCH.tar.gz" -C "$STAGE_DIR" Simage.app

# DMG installer
ln -s /Applications "$STAGE_DIR/Applications"
hdiutil create -volname "Simage $TAG" -srcfolder "$STAGE_DIR" -ov -format UDZO \
  "$DIST_DIR/Simage-$TAG-macos-$ARCH.dmg"

rm -rf "$STAGE_DIR"
ls -lh "$DIST_DIR"/Simage-"$TAG"-macos-"$ARCH".*

#!/usr/bin/env bash
set -euo pipefail

TAG="${1:?Usage: package-deb.sh <tag> <binary_path>}"
BIN_PATH="${2:?Missing binary path}"
VER="${TAG#v}"

DIST_DIR="dist"
DEB_ROOT="$DIST_DIR/deb-stage"

rm -rf "$DEB_ROOT"
mkdir -p "$DEB_ROOT/DEBIAN" \
         "$DEB_ROOT/usr/bin" \
         "$DEB_ROOT/usr/share/applications" \
         "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps" \
         "$DIST_DIR"

cp "$BIN_PATH" "$DEB_ROOT/usr/bin/simage"
chmod 755 "$DEB_ROOT/usr/bin/simage"

if [ -f "assets/simage.png" ]; then
  cp "assets/simage.png" "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps/simage.png"
fi

cat > "$DEB_ROOT/usr/share/applications/simage.desktop" <<EOF
[Desktop Entry]
Name=Simage
GenericName=Image Viewer
Comment=Fast GPU-accelerated image viewer (See Image)
Exec=/usr/bin/simage %F
Icon=simage
Terminal=false
Type=Application
Categories=Graphics;Viewer;2DGraphics;
MimeType=image/png;image/jpeg;image/webp;image/gif;image/bmp;image/tiff;image/svg+xml;image/avif;image/jxl;image/heic;image/heif;image/x-icon;
EOF

cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: simage
Version: ${VER}
Section: graphics
Priority: optional
Architecture: amd64
Maintainer: Simage Contributors <https://github.com/lovebai/Simage>
Description: Fast, modern GPU-accelerated image viewer built with Rust and GPUI
 Simage (See Image) is a lightweight image viewer supporting PNG, JPEG, WebP,
 GIF, SVG, AVIF, JPEG XL, HEIC, Camera RAW, EXIF/GPS/AI metadata, color
 adjustments, batch conversion, and WYSIWYG multi-page printing.
EOF

dpkg-deb --build "$DEB_ROOT" "$DIST_DIR/Simage-$TAG-linux-x64.deb"

# Also produce portable tar.gz
PORTABLE_DIR="$DIST_DIR/Simage-$TAG-linux-x64"
rm -rf "$PORTABLE_DIR"
mkdir -p "$PORTABLE_DIR"
cp "$BIN_PATH" "$PORTABLE_DIR/simage"
cp README.md LICENSE "$PORTABLE_DIR/"
tar -czf "$DIST_DIR/Simage-$TAG-linux-x64.tar.gz" -C "$DIST_DIR" "Simage-$TAG-linux-x64"

rm -rf "$DEB_ROOT" "$PORTABLE_DIR"
ls -lh "$DIST_DIR"/Simage-"$TAG"-linux-x64.*

#!/bin/sh
# Builds Riddim for Apple Silicon and packages it as app/target/Riddim.app.
set -eu

# The oldest macOS that Soloist runs on.
export MACOSX_DEPLOYMENT_TARGET=13.0
TARGET=aarch64-apple-darwin

here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../app"
cargo build --release --locked --target "$TARGET" --target-dir target

package=$(cargo pkgid)
version=${package##*[#@]}

app=target/Riddim.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/$TARGET/release/riddim" "$app/Contents/MacOS/riddim"

plist="$app/Contents/Info.plist"
cp "$here/Info.plist" "$plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert CFBundleVersion -string "$version" "$plist"
plutil -insert LSMinimumSystemVersion -string "$MACOSX_DEPLOYMENT_TARGET" "$plist"

icons=target/riddim.iconset
rm -rf "$icons"
mkdir "$icons"
# The picture is 256 pixels wide, so there is no larger size to make.
for size in 16 32 128 256; do
    sips -z "$size" "$size" assets/riddim.png --out "$icons/icon_${size}x${size}.png" >/dev/null
done
for size in 16 128; do
    double=$((size * 2))
    sips -z "$double" "$double" assets/riddim.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns --output "$app/Contents/Resources/riddim.icns" "$icons"

# Signed for this Mac only. Another Mac warns before opening it; see README.md.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Packaged $PWD/$app"

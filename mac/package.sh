#!/bin/sh
# Builds Riddim for Apple Silicon and packages it as app/target/Riddim.app, and
# that as Riddim-Mac.zip beside it, as a release has it. Signs the archive where
# the key of the releases is.
set -eu

# The oldest macOS that Soloist runs on.
export MACOSX_DEPLOYMENT_TARGET=13.0
TARGET=aarch64-apple-darwin

# Paths to the source of the libraries end up in the program. Without this they
# tell everyone the name of whoever built it.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/home"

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
    sips -z "$size" "$size" assets/riddim-mac.png --out "$icons/icon_${size}x${size}.png" >/dev/null
done
for size in 16 128; do
    double=$((size * 2))
    sips -z "$double" "$double" assets/riddim-mac.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns --output "$app/Contents/Resources/riddim.icns" "$icons"

# Signed for this Mac only. Another Mac warns before opening it; see README.md.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Packaged $PWD/$app"

archive=target/Riddim-Mac.zip
rm -f "$archive" "$archive.sig"
ditto -c -k --keepParent "$app" "$archive"
if [ -r "${RIDDIM_RELEASE_KEY:-$HOME/.config/riddim/release-key.pem}" ]; then
    "$here/../sign.sh" "$archive"
else
    echo "Did not sign $archive, as the key of the releases is not on this Mac"
fi

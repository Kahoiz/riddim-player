#!/bin/sh
# Writes the licences of the libraries in Riddim to target/licences.txt. They
# ask to be passed on with the app.
set -eu
cd "$(dirname "$0")"

version=0.9.3
machine=$(uname -m)
case $machine in
    x86_64) checksum=3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4 ;;
    # Docker on a Mac.
    aarch64) checksum=eb4d9ff6ebd2518152a8308729431a04b3836e71d2bd5ead7aea69f91a71162e ;;
    *)
        echo "There is no checksum of cargo-about for $machine" >&2
        exit 1
        ;;
esac
name="cargo-about-$version-$machine-unknown-linux-musl"

tool=$(mktemp -d)
trap 'rm -r "$tool"' EXIT
curl -fsSL -o "$tool/about.tar.gz" \
    "https://github.com/EmbarkStudios/cargo-about/releases/download/$version/$name.tar.gz"
echo "$checksum  $tool/about.tar.gz" | sha256sum --check --quiet
tar xzf "$tool/about.tar.gz" -C "$tool" --strip-components 1

"$tool/cargo-about" generate --locked --fail about.hbs -o target/licences.txt
{
    printf '\n%s\nThe font JetBrains Mono\n\n' "$(printf '=%.0s' $(seq 80))"
    cat assets/fonts/JetBrainsMono-OFL.txt
} >> target/licences.txt

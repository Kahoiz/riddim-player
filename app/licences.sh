#!/bin/sh
# Writes the licences of the libraries in Riddim to target/licences.txt. They
# ask to be passed on with the app.
set -eu
cd "$(dirname "$0")"

version=0.9.3
checksum=3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4
name="cargo-about-$version-x86_64-unknown-linux-musl"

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

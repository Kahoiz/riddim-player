#!/bin/sh
# Signs a file of a release, which Riddim checks before it installs an update.
# Writes the signature beside the file, as <file>.sig. The key is kept outside
# the repository, and whoever has it can release a Riddim that others install.
set -eu
file=${1:?Give the file to sign}
key=${RIDDIM_RELEASE_KEY:-$HOME/.config/riddim/release-key.pem}
if [ ! -r "$key" ]; then
    echo "There is no key to sign with at $key" >&2
    exit 1
fi
openssl pkeyutl -sign -rawin -inkey "$key" -in "$file" -out "$file.sig"
openssl pkeyutl -verify -rawin -inkey "$key" -in "$file" -sigfile "$file.sig" >/dev/null
echo "Signed $file"
